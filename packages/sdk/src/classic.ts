import {
  Account,
  Asset,
  BASE_FEE,
  Operation,
  Transaction,
  TransactionBuilder,
} from "@stellar/stellar-sdk";
import { STROOP } from "./constants.js";
import { mulDivFloor } from "./math.js";

export interface ReclaimableTrustline {
  assetCode: string;
  assetIssuer: string;
  balance: string;
  sellingLiabilities: string;
  buyingLiabilities: string;
}

export interface TrustlineReclaimerParams {
  sourceAccount: Account;
  networkPassphrase: string;
  trustlines: ReclaimableTrustline[];
  gFoundation: string;
  gCollector: string;
  discountPct?: number;
}

export interface TrustlineReclaimerResult {
  transaction: Transaction;
  reclaimedCount: number;
  reclaimedXlmStroops: bigint;
  totalFeeStroops: bigint;
  foundationFeeStroops: bigint;
  collectorFeeStroops: bigint;
}

const MAX_RECLAIM_TRUSTLINES = 90;
const RESERVE_PER_TRUSTLINE_STROOPS = 5_000_000n; // 0.50 XLM
const MAX_BATCH_FEE_STROOPS = 250_000_000n; // 25 XLM cap

function stroopsToStellarAmount(stroops: bigint): string {
  const whole = stroops / STROOP;
  const frac = (stroops % STROOP).toString().padStart(7, "0");
  return `${whole}.${frac}`;
}

/**
 * Atomic Classic Trustline Reclaimer (`<= 90 × ChangeTrustOp(limit='0')` + atomic `80/20` Classic fee split).
 *
 * Skips trustlines with non-zero balances or open DEX liabilities. Routes `80%` directly to
 * `G_FOUNDATION` and `20%` to `G_COLLECTOR` inside ONE atomic Classic transaction (zero background worker).
 */
export function buildTrustlineReclaimerTx(
  params: TrustlineReclaimerParams,
): TrustlineReclaimerResult {
  const eligible = params.trustlines
    .filter(
      (t) =>
        parseFloat(t.balance) === 0 &&
        parseFloat(t.sellingLiabilities || "0") === 0 &&
        parseFloat(t.buyingLiabilities || "0") === 0,
    )
    .slice(0, MAX_RECLAIM_TRUSTLINES);

  if (eligible.length === 0) {
    throw new Error("No eligible zero-balance, zero-liability trustlines to reclaim.");
  }

  const reclaimedXlmStroops = BigInt(eligible.length) * RESERVE_PER_TRUSTLINE_STROOPS;
  // 10% of reclaimed XLM (0.05 XLM per trustline), capped at 25 XLM/batch, minus holder discount
  const baseFee = reclaimedXlmStroops / 10n;
  const cappedFee = baseFee > MAX_BATCH_FEE_STROOPS ? MAX_BATCH_FEE_STROOPS : baseFee;
  const disc = Math.max(0, Math.min(35, params.discountPct ?? 0));
  const totalFeeStroops = mulDivFloor(cappedFee, BigInt(100 - disc), 100n);
  const foundationFeeStroops = mulDivFloor(totalFeeStroops, 80n, 100n);
  const collectorFeeStroops = totalFeeStroops - foundationFeeStroops;

  const builder = new TransactionBuilder(params.sourceAccount, {
    fee: (Number(BASE_FEE) * (eligible.length + 2)).toString(),
    networkPassphrase: params.networkPassphrase,
  });

  for (const tl of eligible) {
    builder.addOperation(
      Operation.changeTrust({
        asset: new Asset(tl.assetCode, tl.assetIssuer),
        limit: "0",
      }),
    );
  }

  if (foundationFeeStroops > 0n) {
    builder.addOperation(
      Operation.payment({
        destination: params.gFoundation,
        asset: Asset.native(),
        amount: stroopsToStellarAmount(foundationFeeStroops),
      }),
    );
  }
  if (collectorFeeStroops > 0n) {
    builder.addOperation(
      Operation.payment({
        destination: params.gCollector,
        asset: Asset.native(),
        amount: stroopsToStellarAmount(collectorFeeStroops),
      }),
    );
  }

  return {
    transaction: builder.setTimeout(120).build(),
    reclaimedCount: eligible.length,
    reclaimedXlmStroops,
    totalFeeStroops,
    foundationFeeStroops,
    collectorFeeStroops,
  };
}

export interface AccountMergerParams {
  sourceAccount: Account;
  sourceBalanceStroops: bigint;
  subentryCount: number;
  destination: string;
  networkPassphrase: string;
  gFoundation: string;
  gCollector: string;
  discountPct?: number;
}

export interface AccountMergerResult {
  transaction: Transaction;
  totalFeeStroops: bigint;
  foundationFeeStroops: bigint;
  collectorFeeStroops: bigint;
}

const FLAT_MERGE_FEE_STROOPS = 20_000_000n; // 2.0 XLM
const LOW_BALANCE_THRESHOLD_STROOPS = 25_000_000n; // 2.5 XLM

/**
 * Atomic Classic Account Merger (`subentryCount === 0` guard + `80/20` fee payments BEFORE `AccountMergeOp`).
 *
 * When merged balance `< 2.5 XLM`, caps fee at `min(2.0 XLM, 10% of merged XLM)`.
 */
export function buildAccountMergerTx(params: AccountMergerParams): AccountMergerResult {
  if (params.subentryCount !== 0) {
    throw new Error(
      `Account still has ${params.subentryCount} subentries (trustlines/offers/signers/data). Reclaim them first.`,
    );
  }
  if (params.sourceBalanceStroops <= 0n) {
    throw new Error("Source account balance must be positive.");
  }

  let baseFee = FLAT_MERGE_FEE_STROOPS;
  if (params.sourceBalanceStroops < LOW_BALANCE_THRESHOLD_STROOPS) {
    const tenPct = params.sourceBalanceStroops / 10n;
    baseFee = tenPct < FLAT_MERGE_FEE_STROOPS ? tenPct : FLAT_MERGE_FEE_STROOPS;
  }

  const disc = Math.max(0, Math.min(35, params.discountPct ?? 0));
  const totalFeeStroops = mulDivFloor(baseFee, BigInt(100 - disc), 100n);
  const foundationFeeStroops = mulDivFloor(totalFeeStroops, 80n, 100n);
  const collectorFeeStroops = totalFeeStroops - foundationFeeStroops;

  const builder = new TransactionBuilder(params.sourceAccount, {
    fee: (Number(BASE_FEE) * 4).toString(),
    networkPassphrase: params.networkPassphrase,
  });

  if (foundationFeeStroops > 0n) {
    builder.addOperation(
      Operation.payment({
        destination: params.gFoundation,
        asset: Asset.native(),
        amount: stroopsToStellarAmount(foundationFeeStroops),
      }),
    );
  }
  if (collectorFeeStroops > 0n) {
    builder.addOperation(
      Operation.payment({
        destination: params.gCollector,
        asset: Asset.native(),
        amount: stroopsToStellarAmount(collectorFeeStroops),
      }),
    );
  }

  builder.addOperation(
    Operation.accountMerge({
      destination: params.destination,
    }),
  );

  return {
    transaction: builder.setTimeout(120).build(),
    totalFeeStroops,
    foundationFeeStroops,
    collectorFeeStroops,
  };
}

/**
 * Classic-to-SEP-41 Native SAC Deployer (`FromAsset`, `0 XLM` protocol fee, zero bridge custody risk).
 * Uses Soroban's native `createStellarAssetContract` (`deploy_stellar_asset_contract_v2` equivalent).
 */
export function buildDeployNativeSacTx(params: {
  sourceAccount: Account;
  assetCode: string;
  assetIssuer: string;
  networkPassphrase: string;
}): Transaction {
  const asset = new Asset(params.assetCode, params.assetIssuer);
  return new TransactionBuilder(params.sourceAccount, {
    fee: BASE_FEE,
    networkPassphrase: params.networkPassphrase,
  })
    .addOperation(Operation.createStellarAssetContract({ asset }))
    .setTimeout(120)
    .build();
}
