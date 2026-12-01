/**
 * Saturn End-to-End Soroban Testnet Deployment Script
 *
 * Uploads all 13 compiled `wasm32v1-none` WASMs (< 64 KiB each), deploys & initializes
 * the complete Saturn protocol in strict dependency order, verifies binary size limits,
 * and outputs `deployments/testnet.json` + `apps/web/.env.testnet`.
 *
 * Usage:
 *   SATURN_DEPLOYER_SECRET=S... npx tsx scripts/deploy-testnet.ts
 *   (or with `--dry-run` to validate all 13 WASMs & sizes without spending Testnet XLM)
 */

import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import {
  Address,
  BASE_FEE,
  Contract,
  hash,
  Keypair,
  nativeToScVal,
  Operation,
  rpc,
  scValToNative,
  TransactionBuilder,
  xdr,
} from "@stellar/stellar-sdk";

const ROOT = resolve(process.cwd());
const WASM_DIR = join(ROOT, "target", "wasm32v1-none", "release");
const MAX_WASM_BYTES = 64 * 1024; // 64 KiB Soroban ledger upload ceiling

const RPC_URL = process.env.SOROBAN_RPC_URL || "https://soroban-testnet.stellar.org";
const NETWORK_PASSPHRASE = "Test SDF Network ; September 2015";
const NATIVE_XLM_SAC =
  process.env.XLM_SAC_ID || "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC";
const REFLECTOR_TESTNET_ORACLE =
  process.env.REFLECTOR_ORACLE_ID || "CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63";

const CONTRACTS = [
  "saturn_governance",
  "saturn_black_hole",
  "saturn_token_locker",
  "saturn_fee_router",
  "saturn_token",
  "saturn_amm",
  "saturn_staking_pool",
  "saturn_launchpad_factory",
  "saturn_xlm_registry",
  "saturn_dao",
  "saturn_airdrop_hub",
  "saturn_nft_factory",
  "saturn_marketplace",
] as const;

function verifyAllWasms(): Record<string, { path: string; bytes: Buffer; kib: number }> {
  const map: Record<string, { path: string; bytes: Buffer; kib: number }> = {};
  for (const name of CONTRACTS) {
    const filePath = join(WASM_DIR, `${name}.wasm`);
    if (!existsSync(filePath)) {
      throw new Error(
        `Missing WASM: ${filePath}. Run 'cargo build --target wasm32v1-none --release --workspace --exclude saturn-math' first.`,
      );
    }
    const size = statSync(filePath).size;
    if (size >= MAX_WASM_BYTES) {
      throw new Error(`${name}.wasm exceeds 64 KiB limit (${(size / 1024).toFixed(2)} KiB)`);
    }
    map[name] = {
      path: filePath,
      bytes: readFileSync(filePath),
      kib: Number((size / 1024).toFixed(2)),
    };
  }
  return map;
}

async function sendOp(
  server: rpc.Server,
  signer: Keypair,
  op: xdr.Operation,
): Promise<xdr.ScVal | undefined> {
  const account = await server.getAccount(signer.publicKey());
  const tx = new TransactionBuilder(account, {
    fee: BASE_FEE,
    networkPassphrase: NETWORK_PASSPHRASE,
  })
    .addOperation(op)
    .setTimeout(120)
    .build();

  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim)) {
    throw new Error(`Simulation failed: ${sim.error}`);
  }
  const assembled = rpc.assembleTransaction(tx, sim).build();
  assembled.sign(signer);

  const sent = await server.sendTransaction(assembled);
  if (sent.status === "ERROR") {
    throw new Error(`Send failed: ${JSON.stringify(sent.errorResult)}`);
  }

  for (let i = 0; i < 40; i++) {
    const res = await server.getTransaction(sent.hash);
    if (res.status === rpc.Api.GetTransactionStatus.SUCCESS) {
      return res.returnValue;
    }
    if (res.status === rpc.Api.GetTransactionStatus.FAILED) {
      throw new Error(`Transaction failed on-chain: ${sent.hash}`);
    }
    await new Promise((r) => setTimeout(r, 1500));
  }
  throw new Error(`Timed out waiting for ${sent.hash}`);
}

async function main() {
  const dryRun = process.argv.includes("--dry-run");
  const wasms = verifyAllWasms();

  console.log("Verified all 13 Saturn Soroban WASM binaries (< 64 KiB):");
  for (const name of CONTRACTS) {
    console.log(`  ✓ ${name}.wasm  (${wasms[name].kib.toFixed(2)} KiB)`);
  }

  if (dryRun) {
    console.log("\nDry-run passed. Set SATURN_DEPLOYER_SECRET=S... to deploy to Stellar Testnet.");
    return;
  }

  const secret = process.env.SATURN_DEPLOYER_SECRET;
  if (!secret) {
    throw new Error("Missing SATURN_DEPLOYER_SECRET env var (Testnet funded Stellar S... secret key)");
  }

  const deployer = Keypair.fromSecret(secret);
  const foundation = process.env.G_FOUNDATION_ADDRESS || deployer.publicKey();
  const collector = process.env.G_COLLECTOR_ADDRESS || deployer.publicKey();
  const server = new rpc.Server(RPC_URL);

  console.log(`\nDeploying Saturn to Stellar Testnet as ${deployer.publicKey()}...`);

  // 1. Upload all 13 WASMs
  const wasmHashes: Record<string, Buffer> = {};
  for (const name of CONTRACTS) {
    console.log(`  Uploading ${name}.wasm...`);
    const ret = await sendOp(
      server,
      deployer,
      Operation.uploadContractWasm({ wasm: wasms[name].bytes }),
    );
    wasmHashes[name] = ret ? Buffer.from(scValToNative(ret)) : hash(wasms[name].bytes);
  }

  // 2. Deploy singleton protocol contracts
  const deployContract = async (name: (typeof CONTRACTS)[number], saltTag: string): Promise<string> => {
    const salt = hash(Buffer.from(`saturn-testnet-v2.1:${saltTag}`));
    const ret = await sendOp(
      server,
      deployer,
      Operation.createCustomContract({
        address: new Address(deployer.publicKey()),
        wasmHash: wasmHashes[name],
        salt,
      }),
    );
    const id = scValToNative(ret!) as string;
    console.log(`  Deployed ${name}: ${id}`);
    return id;
  };

  const govId = await deployContract("saturn_governance", "gov");
  const bhId = await deployContract("saturn_black_hole", "bh");
  const lockerId = await deployContract("saturn_token_locker", "locker");
  const routerId = await deployContract("saturn_fee_router", "router");
  const ammId = await deployContract("saturn_amm", "amm");
  const factoryId = await deployContract("saturn_launchpad_factory", "factory");
  const registryId = await deployContract("saturn_xlm_registry", "xlm_reg");
  const airdropId = await deployContract("saturn_airdrop_hub", "airdrop");
  const nftId = await deployContract("saturn_nft_factory", "nft");
  const marketId = await deployContract("saturn_marketplace", "market");

  // 3. Initialize in strict dependency order
  console.log("\nInitializing protocol contracts...");
  await sendOp(
    server,
    deployer,
    new Contract(govId).call(
      "initialize",
      new Address(foundation).toScVal(),
      nativeToScVal(172_800n, { type: "u64" }), // 48h mandatory timelock
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(lockerId).call(
      "initialize",
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(routerId).toScVal(),
      new Address(factoryId).toScVal(),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(routerId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(foundation).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(ammId).toScVal(),
      new Address(bhId).toScVal(),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(ammId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(routerId).toScVal(),
      new Address(bhId).toScVal(),
      new Address(factoryId).toScVal(),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(factoryId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(foundation).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(routerId).toScVal(),
      new Address(bhId).toScVal(),
      new Address(lockerId).toScVal(),
      new Address(ammId).toScVal(),
      nativeToScVal(wasmHashes.saturn_token, { type: "bytes" }),
      nativeToScVal(wasmHashes.saturn_staking_pool, { type: "bytes" }),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(registryId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      xdr.ScVal.scvVoid(),
      new Address(routerId).toScVal(),
      new Address(ammId).toScVal(),
      new Address(REFLECTOR_TESTNET_ORACLE).toScVal(),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(airdropId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(routerId).toScVal(),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(nftId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(routerId).toScVal(),
    ),
  );
  await sendOp(
    server,
    deployer,
    new Contract(marketId).call(
      "initialize",
      new Address(govId).toScVal(),
      new Address(NATIVE_XLM_SAC).toScVal(),
      new Address(routerId).toScVal(),
    ),
  );

  // Wire XLMRegistry into FeeRouter for live +5% bidirectional discount checks
  await sendOp(
    server,
    deployer,
    new Contract(routerId).call(
      "set_xlm_registry",
      new Address(foundation).toScVal(),
      new Address(registryId).toScVal(),
    ),
  );

  // Launch Flagship STRN (#1 pinned genesis launch, 0 XLM creation fee)
  const strnRet = await sendOp(
    server,
    deployer,
    new Contract(factoryId).call(
      "create_launch",
      new Address(foundation).toScVal(),
      nativeToScVal("Saturn", { type: "string" }),
      nativeToScVal("STRN", { type: "string" }),
      nativeToScVal("ar://saturn-strn-genesis-manifest-v2", { type: "string" }),
      nativeToScVal(true, { type: "bool" }),
    ),
  );
  const strnTokenId = scValToNative(strnRet!) as string;

  const manifest = {
    network: "testnet",
    rpcUrl: RPC_URL,
    deployedAt: new Date().toISOString(),
    addresses: {
      governance: govId,
      blackHole: bhId,
      tokenLocker: lockerId,
      feeRouter: routerId,
      saturnAmm: ammId,
      launchpadFactory: factoryId,
      xlmRegistry: registryId,
      airdropHub: airdropId,
      nftFactory: nftId,
      marketplace: marketId,
      xlmToken: NATIVE_XLM_SAC,
      strnToken: strnTokenId,
      gFoundation: foundation,
      gCollector: collector,
    },
    wasmSizesKiB: Object.fromEntries(CONTRACTS.map((c) => [c, wasms[c].kib])),
  };

  mkdirSync(join(ROOT, "deployments"), { recursive: true });
  writeFileSync(join(ROOT, "deployments", "testnet.json"), JSON.stringify(manifest, null, 2));
  writeFileSync(
    join(ROOT, "apps", "web", ".env.testnet"),
    [
      `VITE_STELLAR_NETWORK=testnet`,
      `VITE_GOVERNANCE_ADMIN=${foundation}`,
      `VITE_GOVERNANCE_ID=${govId}`,
      `VITE_FEE_ROUTER_ID=${routerId}`,
      `VITE_SATURN_AMM_ID=${ammId}`,
      `VITE_LAUNCHPAD_FACTORY_ID=${factoryId}`,
      `VITE_XLM_REGISTRY_ID=${registryId}`,
      `VITE_AIRDROP_HUB_ID=${airdropId}`,
      `VITE_NFT_FACTORY_ID=${nftId}`,
      `VITE_MARKETPLACE_ID=${marketId}`,
      `VITE_STRN_TOKEN_ID=${strnTokenId}`,
    ].join("\n") + "\n",
  );

  console.log("\nTestnet deployment complete! Manifest saved to deployments/testnet.json.");
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
