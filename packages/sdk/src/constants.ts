export const DECIMALS = 7;
export const STROOP = 10_000_000n;
export const FEE_DENOM = 10_000_000n;
export const BPS_DENOM = 10_000n;
export const SCALE_12 = 1_000_000_000_000n;
export const SCALE_18 = 1_000_000_000_000_000_000n;

export const YEAR_SECS = 31_536_000;
export const DAY_SECS = 86_400;
export const WEEK_SECS = 604_800;
export const EPOCH_SECS = 1_209_600; // 14 days
export const MATURITY_SECS = 63_072_000; // 730 days (2 years)
export const WARMUP_SECS = 259_200; // 72 hours
export const POWER_DOWN_SECS = 259_200; // 72 hours

export const MIN_AMM_LAUNCHPAD_FEE_BPS = 30;
export const MAX_AMM_FEE_BPS = 100;
export const DEFAULT_AMM_LAUNCHPAD_FEE_BPS = 50;
export const STD_AMM_FEE_BPS = 30;

// Standard Launchpad Token (1,000,000,000 TOK, decimals = 7)
export const STD_TOTAL_SUPPLY = 10_000_000_000_000_000n;
export const STD_T_CURVE = 5_000_000_000_000_000n;
export const STD_T_AMM = 1_500_000_000_000_000n;
export const STD_T_STAKING = 3_000_000_000_000_000n;
export const STD_T_VESTING = 500_000_000_000_000n;
export const STD_X_TARGET = 300_000_000_000n; // 30,000 XLM net
export const STD_X_AMM = 294_000_000_000n; // 29,400 XLM
export const STD_X0 = 132_352_941_177n;
export const STD_Y0 = 7_205_882_352_950_000n;
export const STD_MIN_EFFECTIVE_SP = 10_000_000_000_000n; // 1,000,000 TOK

// Flagship STRN Token (21,000,000 STRN, decimals = 7)
export const STRN_TOTAL_SUPPLY = 210_000_000_000_000n;
export const STRN_T_CURVE = 80_000_000_000_000n;
export const STRN_T_AMM = 30_000_000_000_000n;
export const STRN_T_STAKING = 50_000_000_000_000n;
export const STRN_T_VESTING = 50_000_000_000_000n;
export const STRN_X_TARGET = 500_000_000_000n; // 50,000 XLM net
export const STRN_X_AMM = 500_000_000_000n;
export const STRN_X0 = 300_000_000_000n;
export const STRN_Y0 = 128_000_000_000_000n;
export const STRN_MIN_EFFECTIVE_SP = 210_000_000_000n; // 21,000 STRN

export const LAUNCH_CREATION_FEE_XLM = 500_000_000n; // 50 XLM
export const CUSTOM_TOKEN_FEE_XLM = 750_000_000n; // 75 XLM
export const TOKEN_LOCKER_FEE_XLM = 250_000_000n; // 25 XLM

// Holder discount thresholds (in SP stroops)
export const SP_TIER_ORBIT = 10_000_000_000n; // 1,000 SP
export const SP_TIER_RING = 100_000_000_000n; // 10,000 SP
export const SP_TIER_TITAN = 500_000_000_000n; // 50,000 SP

// Media staging quotas (SATURN_MASTER_PLAN §3.2)
export const MAX_TOKEN_ICON_BYTES = 2 * 1024 * 1024; // 2 MB
export const MAX_NFT_BASE_BUNDLE_BYTES = 25 * 1024 * 1024; // 25 MB

export type SaturnNetwork = "testnet" | "mainnet";

export interface NetworkConfig {
  network: SaturnNetwork;
  rpcUrl: string;
  horizonUrl: string;
  networkPassphrase: string;
  nativeXlmSac: string;
  explorerBaseUrl: string;
}

export const NETWORK_CONFIGS: Record<SaturnNetwork, NetworkConfig> = {
  testnet: {
    network: "testnet",
    rpcUrl: "https://soroban-testnet.stellar.org",
    horizonUrl: "https://horizon-testnet.stellar.org",
    networkPassphrase: "Test SDF Network ; September 2015",
    nativeXlmSac: "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC",
    explorerBaseUrl: "https://stellar.expert/explorer/testnet",
  },
  mainnet: {
    network: "mainnet",
    rpcUrl: "https://soroban-rpc.mainnet.stellar.gateway.fm",
    horizonUrl: "https://horizon.stellar.org",
    networkPassphrase: "Public Global Stellar Network ; September 2015",
    nativeXlmSac: "CAS3J7GYLGXMF6TDJBBYYSE3HQ6BBSMLNUQ34T6TZMYMW2EVH34XOWMA",
    explorerBaseUrl: "https://stellar.expert/explorer/public",
  },
};

export interface SaturnAddresses {
  governance: string;
  blackHole: string;
  tokenLocker: string;
  feeRouter: string;
  saturnAmm: string;
  launchpadFactory: string;
  xlmToken: string;
  strnToken: string;
  strnStakingPool: string;
  xlmRegistry?: string;
  saturnDao?: string;
  airdropHub?: string;
  nftFactory?: string;
  marketplace?: string;
  gFoundation: string;
  gCollector: string;
}
