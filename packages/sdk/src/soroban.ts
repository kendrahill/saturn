import {
  Address,
  BASE_FEE,
  Contract,
  nativeToScVal,
  Operation,
  rpc,
  scValToNative,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";
import { NETWORK_CONFIGS, type NetworkConfig, type SaturnNetwork } from "./constants.js";

export type TwoStepPhase =
  | "simulating"
  | "restoring_sign"
  | "restoring_submit"
  | "signing"
  | "submitting"
  | "confirmed";

export interface TwoStepInvokeParams {
  sourcePublicKey: string;
  operation: xdr.Operation;
  signTransaction: (txXdr: string) => Promise<string>;
  onPhase?: (phase: TwoStepPhase, detail?: string) => void;
  timeoutSecs?: number;
}

export interface TwoStepInvokeResult {
  hash: string;
  restoredFootprint: boolean;
  restoreTxHash?: string;
  returnValue?: unknown;
}

/**
 * Worker-Free Soroban RPC Client with Automatic 2-Tx `RestoreFootprintOp -> InvokeHostFunctionOp` UX.
 *
 * Because Soroban forbids combining `RestoreFootprintOp` with `InvokeHostFunctionOp` in a single
 * transaction, whenever RPC simulation detects an archived ledger entry (`restorePreamble`),
 * this wrapper prompts a clean 2-step flow:
 *   Tx 1: `RestoreFootprintOp` (restores cold entries on-demand — zero TTL keeper daemon needed)
 *   Tx 2: `InvokeHostFunctionOp` (re-simulated & submitted cleanly)
 */
export class SaturnSorobanClient {
  public readonly config: NetworkConfig;
  public readonly server: rpc.Server;

  constructor(network: SaturnNetwork = "testnet", customRpcUrl?: string) {
    const base = NETWORK_CONFIGS[network];
    this.config = customRpcUrl ? { ...base, rpcUrl: customRpcUrl } : base;
    this.server = new rpc.Server(this.config.rpcUrl, { allowHttp: customRpcUrl?.startsWith("http://") });
  }

  /** Executes a read-only Soroban simulation and decodes the native JS return value. */
  async readContract<T = unknown>(
    contractId: string,
    method: string,
    args: xdr.ScVal[] = [],
    sourcePublicKey = "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
  ): Promise<T> {
    const contract = new Contract(contractId);
    const dummyAccount = await this.server.getAccount(sourcePublicKey).catch(() => ({
      accountId: () => sourcePublicKey,
      sequenceNumber: () => "0",
      incrementSequenceNumber: () => {},
    }));

    const tx = new TransactionBuilder(dummyAccount as never, {
      fee: BASE_FEE,
      networkPassphrase: this.config.networkPassphrase,
    })
      .addOperation(contract.call(method, ...args))
      .setTimeout(30)
      .build();

    const sim = await this.server.simulateTransaction(tx);
    if (rpc.Api.isSimulationError(sim)) {
      throw new Error(`Soroban read error (${method}): ${sim.error}`);
    }
    if (!("result" in sim) || !sim.result) {
      throw new Error(`Soroban read returned no result (${method})`);
    }
    return scValToNative(sim.result.retval) as T;
  }

  /**
   * Simulates, transparently restores archived entries via a separate `RestoreFootprintOp` tx
   * if `restorePreamble` is returned, signs via wallet, submits, and polls until confirmed.
   */
  async executeTwoStepInvoke(params: TwoStepInvokeParams): Promise<TwoStepInvokeResult> {
    const { sourcePublicKey, operation, signTransaction, onPhase, timeoutSecs = 120 } = params;

    onPhase?.("simulating");
    let account = await this.server.getAccount(sourcePublicKey);

    let draftTx = new TransactionBuilder(account, {
      fee: BASE_FEE,
      networkPassphrase: this.config.networkPassphrase,
    })
      .addOperation(operation)
      .setTimeout(timeoutSecs)
      .build();

    let sim = await this.server.simulateTransaction(draftTx);
    if (rpc.Api.isSimulationError(sim)) {
      throw new Error(`Transaction simulation failed: ${sim.error}`);
    }

    let restoredFootprint = false;
    let restoreTxHash: string | undefined;

    // Detect archived Soroban ledger entries -> Execute Tx 1: RestoreFootprintOp
    if (rpc.Api.isSimulationRestore(sim)) {
      onPhase?.(
        "restoring_sign",
        "Cold ledger state archived — Step 1/2: sign RestoreFootprint transaction",
      );
      const restoreTx = new TransactionBuilder(account, {
        fee: (BigInt(BASE_FEE) + BigInt(sim.restorePreamble.minResourceFee)).toString(),
        networkPassphrase: this.config.networkPassphrase,
      })
        .setSorobanData(sim.restorePreamble.transactionData.build())
        .addOperation(Operation.restoreFootprint({}))
        .setTimeout(timeoutSecs)
        .build();

      const signedRestoreXdr = await signTransaction(restoreTx.toXDR());
      onPhase?.("restoring_submit", "Submitting footprint restoration to Stellar...");
      const restoreRes = await this.submitAndPoll(signedRestoreXdr);
      restoredFootprint = true;
      restoreTxHash = restoreRes.hash;

      // Refresh sequence number & re-simulate Tx 2: InvokeHostFunctionOp
      onPhase?.("simulating", "Footprint restored — re-simulating Step 2/2 invocation...");
      account = await this.server.getAccount(sourcePublicKey);
      draftTx = new TransactionBuilder(account, {
        fee: BASE_FEE,
        networkPassphrase: this.config.networkPassphrase,
      })
        .addOperation(operation)
        .setTimeout(timeoutSecs)
        .build();

      sim = await this.server.simulateTransaction(draftTx);
      if (rpc.Api.isSimulationError(sim)) {
        throw new Error(`Post-restore simulation failed: ${sim.error}`);
      }
    }

    const assembled = rpc.assembleTransaction(draftTx, sim).build();
    onPhase?.("signing", restoredFootprint ? "Step 2/2: sign contract invocation" : "Sign transaction in wallet");
    const signedXdr = await signTransaction(assembled.toXDR());

    onPhase?.("submitting", "Broadcasting to Soroban RPC...");
    const finalRes = await this.submitAndPoll(signedXdr);
    onPhase?.("confirmed", finalRes.hash);

    return {
      hash: finalRes.hash,
      restoredFootprint,
      restoreTxHash,
      returnValue: finalRes.returnValue,
    };
  }

  async submitAndPoll(signedXdr: string): Promise<{ hash: string; returnValue?: unknown }> {
    const parsed = TransactionBuilder.fromXDR(signedXdr, this.config.networkPassphrase);
    const sendRes = await this.server.sendTransaction(parsed);
    if (sendRes.status === "ERROR") {
      throw new Error(`Transaction rejected: ${JSON.stringify(sendRes.errorResult ?? sendRes)}`);
    }

    const hash = sendRes.hash;
    for (let attempt = 0; attempt < 30; attempt++) {
      const txRes = await this.server.getTransaction(hash);
      if (txRes.status === rpc.Api.GetTransactionStatus.SUCCESS) {
        const retval = txRes.returnValue ? scValToNative(txRes.returnValue) : undefined;
        return { hash, returnValue: retval };
      }
      if (txRes.status === rpc.Api.GetTransactionStatus.FAILED) {
        throw new Error(`Transaction failed on-chain (hash: ${hash})`);
      }
      await new Promise((r) => setTimeout(r, 1500));
    }
    throw new Error(`Transaction confirmation timed out (hash: ${hash})`);
  }
}

// ============================================================================
// Typed Phase 1 Soroban Operation Builders
// ============================================================================

export const SaturnOps = {
  launchpadCreateLaunch(
    factoryId: string,
    creator: string,
    name: string,
    symbol: string,
    metadataUri: string,
    isStrnGenesis = false,
  ): xdr.Operation {
    return new Contract(factoryId).call(
      "create_launch",
      new Address(creator).toScVal(),
      nativeToScVal(name, { type: "string" }),
      nativeToScVal(symbol, { type: "string" }),
      nativeToScVal(metadataUri, { type: "string" }),
      nativeToScVal(isStrnGenesis, { type: "bool" }),
    );
  },

  launchpadBuy(
    factoryId: string,
    buyer: string,
    tokenId: string,
    maxXlmIn: bigint,
    minTokensOut: bigint,
  ): xdr.Operation {
    return new Contract(factoryId).call(
      "buy",
      new Address(buyer).toScVal(),
      new Address(tokenId).toScVal(),
      nativeToScVal(maxXlmIn, { type: "i128" }),
      nativeToScVal(minTokensOut, { type: "i128" }),
    );
  },

  launchpadSell(
    factoryId: string,
    seller: string,
    tokenId: string,
    tokenAmount: bigint,
    minXlmOut: bigint,
  ): xdr.Operation {
    return new Contract(factoryId).call(
      "sell",
      new Address(seller).toScVal(),
      new Address(tokenId).toScVal(),
      nativeToScVal(tokenAmount, { type: "i128" }),
      nativeToScVal(minXlmOut, { type: "i128" }),
    );
  },

  launchpadClaimCreatorXlm(factoryId: string, creator: string): xdr.Operation {
    return new Contract(factoryId).call("claim_creator_xlm", new Address(creator).toScVal());
  },

  launchpadClaimVesting(factoryId: string, tokenId: string): xdr.Operation {
    return new Contract(factoryId).call("claim_creator_vesting", new Address(tokenId).toScVal());
  },

  launchpadFlushPostGradBuyback(factoryId: string, tokenId: string): xdr.Operation {
    return new Contract(factoryId).call("flush_post_grad_buyback", new Address(tokenId).toScVal());
  },

  ammSwap(
    ammId: string,
    caller: string,
    tokenId: string,
    xlmToToken: boolean,
    amountIn: bigint,
    minOut: bigint,
    recipient = caller,
  ): xdr.Operation {
    return new Contract(ammId).call(
      "swap",
      new Address(caller).toScVal(),
      new Address(tokenId).toScVal(),
      nativeToScVal(xlmToToken, { type: "bool" }),
      nativeToScVal(amountIn, { type: "i128" }),
      nativeToScVal(minOut, { type: "i128" }),
      new Address(recipient).toScVal(),
      nativeToScVal(false, { type: "bool" }),
    );
  },

  ammAddLiquidity(
    ammId: string,
    provider: string,
    tokenId: string,
    xlmAmount: bigint,
    tokAmount: bigint,
    minLp: bigint,
  ): xdr.Operation {
    return new Contract(ammId).call(
      "add_liquidity",
      new Address(provider).toScVal(),
      new Address(tokenId).toScVal(),
      nativeToScVal(xlmAmount, { type: "i128" }),
      nativeToScVal(tokAmount, { type: "i128" }),
      nativeToScVal(minLp, { type: "i128" }),
    );
  },

  ammRemoveLiquidity(
    ammId: string,
    provider: string,
    tokenId: string,
    lpAmount: bigint,
    minXlm: bigint,
    minTok: bigint,
  ): xdr.Operation {
    return new Contract(ammId).call(
      "remove_liquidity",
      new Address(provider).toScVal(),
      new Address(tokenId).toScVal(),
      nativeToScVal(lpAmount, { type: "i128" }),
      nativeToScVal(minXlm, { type: "i128" }),
      nativeToScVal(minTok, { type: "i128" }),
    );
  },

  ammClaimCreatorXlm(ammId: string, creator: string): xdr.Operation {
    return new Contract(ammId).call("claim_creator_xlm", new Address(creator).toScVal());
  },

  stakingStake(poolId: string, user: string, amount: bigint): xdr.Operation {
    return new Contract(poolId).call(
      "stake",
      new Address(user).toScVal(),
      nativeToScVal(amount, { type: "i128" }),
    );
  },

  stakingClaimRewards(poolId: string, user: string): xdr.Operation {
    return new Contract(poolId).call("claim_rewards", new Address(user).toScVal());
  },

  stakingPowerDown(poolId: string, user: string, unstakeAmount: bigint): xdr.Operation {
    return new Contract(poolId).call(
      "power_down",
      new Address(user).toScVal(),
      nativeToScVal(unstakeAmount, { type: "i128" }),
    );
  },

  stakingWithdrawPowerDown(poolId: string, user: string): xdr.Operation {
    return new Contract(poolId).call("withdraw_power_down", new Address(user).toScVal());
  },

  stakingVoteAmmFee(poolId: string, user: string, feeBps: number): xdr.Operation {
    return new Contract(poolId).call(
      "vote_amm_fee",
      new Address(user).toScVal(),
      nativeToScVal(feeBps, { type: "u32" }),
    );
  },

  stakingFundRewardsXlm(
    poolId: string,
    from: string,
    xlmAmount: bigint,
    minTokensOut: bigint,
  ): xdr.Operation {
    return new Contract(poolId).call(
      "fund_rewards_xlm",
      new Address(from).toScVal(),
      nativeToScVal(xlmAmount, { type: "i128" }),
      nativeToScVal(minTokensOut, { type: "i128" }),
    );
  },

  feeRouterFlushBuyback(feeRouterId: string): xdr.Operation {
    return new Contract(feeRouterId).call("flush_buyback");
  },

  feeRouterSweepCollectorXlm(feeRouterId: string, collector: string, amount: bigint): xdr.Operation {
    return new Contract(feeRouterId).call(
      "sweep_collector_xlm",
      new Address(collector).toScVal(),
      nativeToScVal(amount, { type: "i128" }),
    );
  },

  governanceQueueParamI128(govId: string, param: string, value: bigint): xdr.Operation {
    return new Contract(govId).call(
      "queue_param_i128",
      nativeToScVal(param, { type: "symbol" }),
      nativeToScVal(value, { type: "i128" }),
    );
  },

  governanceExecuteAction(govId: string, actionId: bigint): xdr.Operation {
    return new Contract(govId).call(
      "execute_action",
      nativeToScVal(actionId, { type: "u64" }),
    );
  },

  tokenMakeImmutable(tokenId: string): xdr.Operation {
    return new Contract(tokenId).call("make_immutable");
  },
};
