import {
  STD_T_AMM,
  STD_T_CURVE,
  STD_TOTAL_SUPPLY,
  STD_X0,
  STD_X_AMM,
  STD_X_TARGET,
  STD_Y0,
  STROOP,
  STRN_T_AMM,
  STRN_T_CURVE,
  STRN_TOTAL_SUPPLY,
  STRN_X0,
  STRN_X_AMM,
  STRN_X_TARGET,
  STRN_Y0,
} from "@saturn/sdk";

export interface SaturnTokenMarket {
  tokenId: string;
  symbol: string;
  name: string;
  tagline: string;
  creator: string;
  metadataUri: string;
  isStrn: boolean;
  isImmutable: boolean;
  lpLockedPermanent: boolean;
  graduated: boolean;
  spotlightActive: boolean;
  totalSupply: bigint;
  // Bonding curve state (if !graduated)
  xCur: bigint;
  yCur: bigint;
  xRaised: bigint;
  xTarget: bigint;
  tCurve: bigint;
  tokensSold: bigint;
  buybackBufferXlm: bigint;
  // AMM state (if graduated)
  reserveXlm: bigint;
  reserveTok: bigint;
  ammFeeBps: number;
  twap30mXlm: number;
  // Metrics
  priceXlm: number;
  change24hPct: number;
  volume24hXlm: number;
  blackHoleStroops: bigint;
  stakingPoolId: string;
  stakingAprPct: number;
  unreleasedReserve: bigint;
  fastReserve: bigint;
  sparkline: number[];
}

export interface UserStakeLotView {
  epoch: number;
  amount: bigint;
  stakedAt: number;
}

export interface PendingPowerDownView {
  amount: bigint;
  unlockAt: number;
}

export interface UserStakingPosition {
  tokenId: string;
  symbol: string;
  maturedAmount: bigint;
  lots: UserStakeLotView[];
  pendingRewards: bigint;
  pendingPowerDowns: PendingPowerDownView[];
  votedFeeBps: number;
}

export interface CreatorClaimableBreakdown {
  curveFeesXlm: bigint;
  graduationBonusesXlm: bigint;
  ammFeesXlm: bigint;
  nftRoyaltiesXlm: bigint;
  bidEscrowRefundsXlm: bigint;
  vestingTokens: Array<{
    tokenId: string;
    symbol: string;
    weeksUnlocked: number;
    totalWeeks: number;
    claimableStroops: bigint;
  }>;
}

const NOW_SECS = Math.floor(Date.now() / 1000);

/**
 * Initial testnet/live showcase state hydrated immediately alongside Soroban RPC reads.
 * Every numeric value uses exact locked SATURN_MASTER_PLAN v2.1 constants (`decimals = 7`).
 */
export const INITIAL_MARKETS: SaturnTokenMarket[] = [
  {
    tokenId: "CCIT6W4LVQBAFHQWLEKLQPQPTXI4KMPETOZVXJKAUPEVJ5VQT43OTHZR",
    symbol: "STRN",
    name: "Saturn",
    tagline: "Flagship DAO governance, discount utility & perpetual buy-and-black-hole sink",
    creator: "GAEKEAT53UTVWVUK7QJZR4CMQGN4D3D2G7TFTN34XRI5QJPJC6V4ATPB",
    metadataUri: "ar://saturn-strn-genesis-manifest-v2",
    isStrn: true,
    isImmutable: true,
    lpLockedPermanent: true,
    graduated: true,
    spotlightActive: true,
    totalSupply: STRN_TOTAL_SUPPLY,
    xCur: STRN_X0 + STRN_X_TARGET,
    yCur: STRN_Y0 - STRN_T_CURVE,
    xRaised: STRN_X_TARGET,
    xTarget: STRN_X_TARGET,
    tCurve: STRN_T_CURVE,
    tokensSold: STRN_T_CURVE,
    buybackBufferXlm: 48_250_0000n,
    reserveXlm: STRN_X_AMM + 14_200n * STROOP,
    reserveTok: STRN_T_AMM - 610_000n * STROOP,
    ammFeeBps: 50,
    twap30mXlm: 0.0268,
    priceXlm: 0.0269,
    change24hPct: 14.82,
    volume24hXlm: 184_920,
    blackHoleStroops: 1_248_500n * STROOP,
    stakingPoolId: "CSTKP7STRNSTAKINGPOOL0000000000000000000000000000000001",
    stakingAprPct: 24.6,
    unreleasedReserve: 4_812_400n * STROOP,
    fastReserve: 142_800n * STROOP,
    sparkline: [0.0218, 0.0224, 0.0231, 0.0229, 0.0242, 0.0251, 0.0259, 0.0264, 0.0269],
  },
  {
    tokenId: "CORBIT7COMMUNITYCURVE0000000000000000000000000000000002",
    symbol: "ORBT",
    name: "Orbital Labs",
    tagline: "Zero-MEV Stellar liquidity router — bonding curve 74.2% to graduation",
    creator: "GCREATOR7ORBITALLABS00000000000000000000000000000000002",
    metadataUri: "ar://orbital-labs-metadata-sha256",
    isStrn: false,
    isImmutable: true,
    lpLockedPermanent: false,
    graduated: false,
    spotlightActive: true,
    totalSupply: STD_TOTAL_SUPPLY,
    xCur: STD_X0 + 22_260n * STROOP,
    yCur: 2_685_410_000_000_000n,
    xRaised: 22_260n * STROOP,
    xTarget: STD_X_TARGET,
    tCurve: STD_T_CURVE,
    tokensSold: 4_520_472_352_950_000n,
    buybackBufferXlm: 51_400_0000n,
    reserveXlm: 0n,
    reserveTok: 0n,
    ammFeeBps: 50,
    twap30mXlm: 0.000132,
    priceXlm: 0.0001322,
    change24hPct: 38.4,
    volume24hXlm: 61_300,
    blackHoleStroops: 0n,
    stakingPoolId: "",
    stakingAprPct: 0,
    unreleasedReserve: 0n,
    fastReserve: 0n,
    sparkline: [0.000084, 0.000091, 0.000098, 0.000105, 0.000112, 0.000119, 0.000127, 0.0001322],
  },
  {
    tokenId: "CNOVA7GRADUATEDPOOL000000000000000000000000000000000003",
    symbol: "NOVA",
    name: "Nova Stellar",
    tagline: "Graduated gaming & Soroban arcade rewards token — 100% LP locked permanently",
    creator: "GCREATOR7NOVASTELLAR00000000000000000000000000000000003",
    metadataUri: "ipfs://QmNovaStellarImmutableManifest",
    isStrn: false,
    isImmutable: true,
    lpLockedPermanent: true,
    graduated: true,
    spotlightActive: false,
    totalSupply: STD_TOTAL_SUPPLY,
    xCur: STD_X0 + STD_X_TARGET,
    yCur: STD_Y0 - STD_T_CURVE,
    xRaised: STD_X_TARGET,
    xTarget: STD_X_TARGET,
    tCurve: STD_T_CURVE,
    tokensSold: STD_T_CURVE,
    buybackBufferXlm: 18_500_0000n,
    reserveXlm: STD_X_AMM + 6_400n * STROOP,
    reserveTok: STD_T_AMM - 26_100_000n * STROOP,
    ammFeeBps: 65,
    twap30mXlm: 0.000288,
    priceXlm: 0.000289,
    change24hPct: 9.15,
    volume24hXlm: 44_710,
    blackHoleStroops: 14_820_000n * STROOP,
    stakingPoolId: "CSTKP7NOVASTAKINGPOOL0000000000000000000000000000000003",
    stakingAprPct: 19.4,
    unreleasedReserve: 294_100_000n * STROOP,
    fastReserve: 3_420_000n * STROOP,
    sparkline: [0.000251, 0.000258, 0.000264, 0.000261, 0.000274, 0.000281, 0.000289],
  },
  {
    tokenId: "CPULSR7COMMUNITYCURVE0000000000000000000000000000000004",
    symbol: "PLSR",
    name: "Pulsar Pay",
    tagline: "Instant Stellar anchor settlement & remittance utility — bonding curve 31.8%",
    creator: "GCREATOR7PULSARPAY0000000000000000000000000000000000004",
    metadataUri: "ar://pulsar-pay-icon-meta-v1",
    isStrn: false,
    isImmutable: false,
    lpLockedPermanent: false,
    graduated: false,
    spotlightActive: false,
    totalSupply: STD_TOTAL_SUPPLY,
    xCur: STD_X0 + 9_540n * STROOP,
    yCur: 4_187_620_000_000_000n,
    xRaised: 9_540n * STROOP,
    xTarget: STD_X_TARGET,
    tCurve: STD_T_CURVE,
    tokensSold: 3_018_262_352_950_000n,
    buybackBufferXlm: 21_900_0000n,
    reserveXlm: 0n,
    reserveTok: 0n,
    ammFeeBps: 50,
    twap30mXlm: 0.0000544,
    priceXlm: 0.0000544,
    change24hPct: -2.14,
    volume24hXlm: 18_450,
    blackHoleStroops: 0n,
    stakingPoolId: "",
    stakingAprPct: 0,
    unreleasedReserve: 0n,
    fastReserve: 0n,
    sparkline: [0.000057, 0.000056, 0.000055, 0.000056, 0.000055, 0.0000544],
  },
];

export const INITIAL_STAKING_POSITIONS: UserStakingPosition[] = [
  {
    tokenId: INITIAL_MARKETS[0].tokenId,
    symbol: "STRN",
    maturedAmount: 5_000n * STROOP,
    lots: [
      {
        epoch: Math.floor((NOW_SECS - 180 * 86_400) / 1_209_600),
        amount: 12_000n * STROOP,
        stakedAt: NOW_SECS - 180 * 86_400, // 180d -> ~1.49x, warmed >= 72h
      },
      {
        epoch: Math.floor((NOW_SECS - 18 * 86_400) / 1_209_600),
        amount: 4_500n * STROOP,
        stakedAt: NOW_SECS - 18 * 86_400, // 18d -> ~1.05x, warmed >= 72h
      },
      {
        epoch: Math.floor((NOW_SECS - 3600 * 14) / 1_209_600),
        amount: 1_500n * STROOP,
        stakedAt: NOW_SECS - 3600 * 14, // 14h -> Day-0 yield active, utility warmup 58h left
      },
    ],
    pendingRewards: 312_450_0000n,
    pendingPowerDowns: [
      {
        amount: 500n * STROOP,
        unlockAt: NOW_SECS + 3600 * 41,
      },
    ],
    votedFeeBps: 50,
  },
  {
    tokenId: INITIAL_MARKETS[2].tokenId,
    symbol: "NOVA",
    maturedAmount: 0n,
    lots: [
      {
        epoch: Math.floor((NOW_SECS - 45 * 86_400) / 1_209_600),
        amount: 250_000n * STROOP,
        stakedAt: NOW_SECS - 45 * 86_400,
      },
    ],
    pendingRewards: 14_820_5000n,
    pendingPowerDowns: [],
    votedFeeBps: 65,
  },
];

export const INITIAL_CREATOR_CLAIMS: CreatorClaimableBreakdown = {
  curveFeesXlm: 84_215_0000n,
  graduationBonusesXlm: 200_000_0000n,
  ammFeesXlm: 112_640_0000n,
  nftRoyaltiesXlm: 34_500_0000n,
  bidEscrowRefundsXlm: 0n,
  vestingTokens: [
    {
      tokenId: INITIAL_MARKETS[2].tokenId,
      symbol: "NOVA",
      weeksUnlocked: 4,
      totalWeeks: 20,
      claimableStroops: 10_000_000n * STROOP,
    },
  ],
};
