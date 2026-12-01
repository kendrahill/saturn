import { describe, expect, it } from "vitest";
import { Account, Keypair } from "@stellar/stellar-sdk";
import {
  buildAccountMergerTx,
  buildDeployNativeSacTx,
  buildTrustlineReclaimerTx,
  computeHolderDiscountPct,
  formatStroops,
  parseStroops,
  quoteAmmLaunchpadBuy,
  quoteAmmLaunchpadSell,
  quoteCurveBuy,
  SP_TIER_TITAN,
  STD_T_AMM,
  STD_T_CURVE,
  STD_X0,
  STD_X_AMM,
  STD_X_TARGET,
  STD_Y0,
  STROOP,
} from "./index.js";

describe("@saturn/sdk math & classic builders", () => {
  it("matches Rust saturn-math curve partial-fill & exact 0 overflow", () => {
    const q = quoteCurveBuy(STD_X0, STD_Y0, 0n, STD_X_TARGET, 40_000n * STROOP, 0);
    expect(q).not.toBeNull();
    expect(q!.willGraduate).toBe(true);
    expect(q!.dxAcceptedNet).toBe(STD_X_TARGET);
    expect(q!.tokensOut).toBe(STD_T_CURVE);
    expect(q!.xlmRefunded).toBeGreaterThan(0n);
    expect(q!.userXlmPaid + q!.xlmRefunded).toBe(40_000n * STROOP);
  });

  it("matches Rust FEE_DENOM = 10_000_000 AMM two-sided swaps with Titan+.xlm 35% discount", () => {
    const disc = computeHolderDiscountPct(SP_TIER_TITAN, true);
    expect(disc).toBe(35);

    const buy = quoteAmmLaunchpadBuy(STD_X_AMM, STD_T_AMM, 1_000n * STROOP, 50, disc);
    expect(buy).not.toBeNull();
    expect(buy!.userTokOut).toBeGreaterThan(0n);
    expect(buy!.stakingTok).toBe(buy!.blackholeTok);
    expect(buy!.userXlmPaid).toBeLessThan(1_000n * STROOP);

    const sell = quoteAmmLaunchpadSell(STD_X_AMM, STD_T_AMM, 1_000_000n * STROOP, 31, 0);
    expect(sell).not.toBeNull();
    expect(sell!.userXlmOut).toBeGreaterThan(0n);
  });

  it("formats and parses 7-decimal stroops accurately", () => {
    expect(parseStroops("1,234.5678901")).toBe(12_345_678_901n);
    expect(formatStroops(12_345_678_901n, 4)).toBe("1,234.5678");
  });

  it("builds atomic <= 90-op Classic Trustline Reclaimer with 80/20 Foundation/Collector split", () => {
    const user = Keypair.random().publicKey();
    const issuer = Keypair.random().publicKey();
    const gFoundation = Keypair.random().publicKey();
    const gCollector = Keypair.random().publicKey();

    const trustlines = Array.from({ length: 95 }, (_, i) => ({
      assetCode: `T${i}`,
      assetIssuer: issuer,
      balance: "0.0000000",
      sellingLiabilities: "0.0000000",
      buyingLiabilities: "0.0000000",
    }));

    const res = buildTrustlineReclaimerTx({
      sourceAccount: new Account(user, "100"),
      networkPassphrase: "Test SDF Network ; September 2015",
      trustlines,
      gFoundation,
      gCollector,
    });

    expect(res.reclaimedCount).toBe(90);
    // 90 ChangeTrustOps + 2 PaymentOps = 92 ops (<= 100 Stellar limit)
    expect(res.transaction.operations.length).toBe(92);
    expect(res.foundationFeeStroops * 100n / res.totalFeeStroops).toBe(80n);
    expect(res.foundationFeeStroops + res.collectorFeeStroops).toBe(res.totalFeeStroops);
  });

  it("enforces subentryCount == 0 and low-balance 10% cap on Account Merger", () => {
    const user = Keypair.random().publicKey();
    const dest = Keypair.random().publicKey();
    const gFoundation = Keypair.random().publicKey();
    const gCollector = Keypair.random().publicKey();

    expect(() =>
      buildAccountMergerTx({
        sourceAccount: new Account(user, "100"),
        sourceBalanceStroops: 100n * STROOP,
        subentryCount: 1,
        destination: dest,
        networkPassphrase: "Test SDF Network ; September 2015",
        gFoundation,
        gCollector,
      }),
    ).toThrow(/subentries/i);

    // Low balance (< 2.5 XLM): 2.0 XLM balance -> 10% = 0.2 XLM fee
    const low = buildAccountMergerTx({
      sourceAccount: new Account(user, "100"),
      sourceBalanceStroops: 20_000_000n,
      subentryCount: 0,
      destination: dest,
      networkPassphrase: "Test SDF Network ; September 2015",
      gFoundation,
      gCollector,
    });
    expect(low.totalFeeStroops).toBe(2_000_000n);
    expect(low.transaction.operations.length).toBe(3); // 2 payments + 1 accountMerge

    // Native SAC deployer builds 1-op createStellarAssetContract tx
    const sacTx = buildDeployNativeSacTx({
      sourceAccount: new Account(user, "100"),
      assetCode: "USDC",
      assetIssuer: dest,
      networkPassphrase: "Test SDF Network ; September 2015",
    });
    expect(sacTx.operations.length).toBe(1);
  });
});
