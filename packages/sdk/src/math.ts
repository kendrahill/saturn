import {
  BPS_DENOM,
  DECIMALS,
  FEE_DENOM,
  MATURITY_SECS,
  MAX_AMM_FEE_BPS,
  MIN_AMM_LAUNCHPAD_FEE_BPS,
  SP_TIER_ORBIT,
  SP_TIER_RING,
  SP_TIER_TITAN,
  STROOP,
} from "./constants.js";

export function mulDivFloor(a: bigint, b: bigint, denom: bigint): bigint {
  if (a < 0n || b < 0n || denom <= 0n) {
    throw new Error("mulDivFloor: invalid arguments");
  }
  return (a * b) / denom;
}

export function mulDivCeil(a: bigint, b: bigint, denom: bigint): bigint {
  if (a < 0n || b < 0n || denom <= 0n) {
    throw new Error("mulDivCeil: invalid arguments");
  }
  const prod = a * b;
  const q = prod / denom;
  return prod % denom > 0n ? q + 1n : q;
}

export interface CurveBuyQuote {
  dxAcceptedNet: bigint;
  creatorXlm: bigint;
  buybackXlm: bigint;
  routerXlm: bigint;
  userXlmPaid: bigint;
  xlmRefunded: bigint;
  yNew: bigint;
  tokensOut: bigint;
  willGraduate: boolean;
}

export interface CurveSellQuote {
  xNew: bigint;
  dxGross: bigint;
  creatorXlm: bigint;
  buybackXlm: bigint;
  routerXlm: bigint;
  userXlmOut: bigint;
}

/** Exact client-side mirror of `saturn_math::quote_curve_buy`. */
export function quoteCurveBuy(
  xCur: bigint,
  yCur: bigint,
  xRaised: bigint,
  xTarget: bigint,
  maxXlmIn: bigint,
  discPct = 0,
): CurveBuyQuote | null {
  if (maxXlmIn <= 0n || xCur <= 0n || yCur <= 0n || xRaised >= xTarget || discPct > 35) {
    return null;
  }
  const disc = BigInt(discPct);
  const grossEquiv = mulDivFloor(maxXlmIn, 20_000n, 20_000n - disc);
  const routerBaseFull = mulDivFloor(grossEquiv, 50n, BPS_DENOM);
  const creatorFull = mulDivFloor(grossEquiv, 30n, BPS_DENOM);
  const buybackFull = mulDivFloor(grossEquiv, 20n, BPS_DENOM);
  const routerActualFull = mulDivFloor(routerBaseFull, 100n - disc, 100n);
  const dxNetFull = grossEquiv - routerBaseFull - creatorFull - buybackFull;

  const remaining = xTarget - xRaised;
  let dxAcceptedNet: bigint;
  let creatorXlm: bigint;
  let buybackXlm: bigint;
  let routerXlm: bigint;
  let willGraduate: boolean;

  if (dxNetFull >= remaining) {
    const dxGrossReq = mulDivCeil(remaining, BPS_DENOM, 9_900n);
    const rBase = mulDivFloor(dxGrossReq, 50n, BPS_DENOM);
    creatorXlm = mulDivFloor(dxGrossReq, 30n, BPS_DENOM);
    buybackXlm = mulDivFloor(dxGrossReq, 20n, BPS_DENOM);
    routerXlm = mulDivFloor(rBase, 100n - disc, 100n);
    const cost = remaining + creatorXlm + buybackXlm + routerXlm;
    if (cost > maxXlmIn) {
      const diff = cost - maxXlmIn;
      if (diff <= routerXlm) {
        routerXlm -= diff;
        dxAcceptedNet = remaining;
        willGraduate = true;
      } else {
        const costFull = dxNetFull + creatorFull + buybackFull + routerActualFull;
        dxAcceptedNet = costFull > maxXlmIn ? dxNetFull - (costFull - maxXlmIn) : dxNetFull;
        if (dxAcceptedNet <= 0n) return null;
        creatorXlm = creatorFull;
        buybackXlm = buybackFull;
        routerXlm = routerActualFull;
        willGraduate = false;
      }
    } else {
      dxAcceptedNet = remaining;
      willGraduate = true;
    }
  } else {
    const cost = dxNetFull + creatorFull + buybackFull + routerActualFull;
    dxAcceptedNet = cost > maxXlmIn ? dxNetFull - (cost - maxXlmIn) : dxNetFull;
    if (dxAcceptedNet <= 0n) return null;
    creatorXlm = creatorFull;
    buybackXlm = buybackFull;
    routerXlm = routerActualFull;
    willGraduate = false;
  }

  const yNew = mulDivCeil(xCur, yCur, xCur + dxAcceptedNet);
  const tokensOut = yCur - yNew;
  if (tokensOut <= 0n) return null;

  const userXlmPaid = dxAcceptedNet + creatorXlm + buybackXlm + routerXlm;
  if (userXlmPaid > maxXlmIn) return null;

  return {
    dxAcceptedNet,
    creatorXlm,
    buybackXlm,
    routerXlm,
    userXlmPaid,
    xlmRefunded: maxXlmIn - userXlmPaid,
    yNew,
    tokensOut,
    willGraduate,
  };
}

/** Exact client-side mirror of `saturn_math::quote_curve_sell`. */
export function quoteCurveSell(
  xCur: bigint,
  yCur: bigint,
  xRaised: bigint,
  dyIn: bigint,
  discPct = 0,
): CurveSellQuote | null {
  if (dyIn <= 0n || xCur <= 0n || yCur <= 0n || xRaised <= 0n || discPct > 35) {
    return null;
  }
  const xNew = mulDivCeil(xCur, yCur, yCur + dyIn);
  const dxGross = xCur - xNew;
  if (dxGross <= 0n || dxGross > xRaised) return null;

  const disc = BigInt(discPct);
  const routerBase = mulDivFloor(dxGross, 50n, BPS_DENOM);
  const creatorXlm = mulDivFloor(dxGross, 30n, BPS_DENOM);
  const buybackXlm = mulDivFloor(dxGross, 20n, BPS_DENOM);
  const routerXlm = mulDivFloor(routerBase, 100n - disc, 100n);
  const userXlmOut = dxGross - creatorXlm - buybackXlm - routerXlm;
  if (userXlmOut <= 0n) return null;

  return { xNew, dxGross, creatorXlm, buybackXlm, routerXlm, userXlmOut };
}

export interface AmmBuyQuote {
  userXlmPaid: bigint;
  creatorXlm: bigint;
  routerXlm: bigint;
  stakingTok: bigint;
  blackholeTok: bigint;
  userTokOut: bigint;
  priceImpactBps: number;
}

export interface AmmSellQuote {
  stakingTok: bigint;
  blackholeTok: bigint;
  creatorXlm: bigint;
  routerXlm: bigint;
  userXlmOut: bigint;
  priceImpactBps: number;
}

/** Exact client-side mirror of `saturn_math::amm_launchpad_buy` (`FEE_DENOM = 10_000_000`). */
export function quoteAmmLaunchpadBuy(
  x0: bigint,
  y0: bigint,
  dxIn: bigint,
  feeBps: number,
  discPct = 0,
): AmmBuyQuote | null {
  if (
    x0 <= 0n ||
    y0 <= 0n ||
    dxIn <= 0n ||
    feeBps < MIN_AMM_LAUNCHPAD_FEE_BPS ||
    feeBps > MAX_AMM_FEE_BPS ||
    discPct > 35
  ) {
    return null;
  }
  const q = BigInt(feeBps) * 125n;
  const creatorXlm = mulDivFloor(dxIn, q, FEE_DENOM);
  const routerBase = mulDivFloor(dxIn, q, FEE_DENOM);
  const routerXlm = mulDivFloor(routerBase, BigInt(100 - discPct), 100n);
  const userXlmPaid = dxIn - (routerBase - routerXlm);

  const dMinus6q = FEE_DENOM - 6n * q;
  const dxPriced = mulDivFloor(dxIn, dMinus6q, FEE_DENOM);
  if (dxPriced <= 0n) return null;

  const dyGross = mulDivFloor(y0, dxPriced, x0 + dxPriced);
  if (dyGross <= 0n || dyGross >= y0) return null;

  const stakingTok = mulDivFloor(dyGross, q, dMinus6q);
  const blackholeTok = mulDivFloor(dyGross, q, dMinus6q);
  const userTokOut = dyGross - stakingTok - blackholeTok;
  if (userTokOut <= 0n) return null;

  const impactBps = Number(mulDivFloor(dxPriced, 10_000n, x0 + dxPriced));
  return {
    userXlmPaid,
    creatorXlm,
    routerXlm,
    stakingTok,
    blackholeTok,
    userTokOut,
    priceImpactBps: impactBps,
  };
}

/** Exact client-side mirror of `saturn_math::amm_launchpad_sell` (`FEE_DENOM = 10_000_000`). */
export function quoteAmmLaunchpadSell(
  x0: bigint,
  y0: bigint,
  dyIn: bigint,
  feeBps: number,
  discPct = 0,
): AmmSellQuote | null {
  if (
    x0 <= 0n ||
    y0 <= 0n ||
    dyIn <= 0n ||
    feeBps < MIN_AMM_LAUNCHPAD_FEE_BPS ||
    feeBps > MAX_AMM_FEE_BPS ||
    discPct > 35
  ) {
    return null;
  }
  const q = BigInt(feeBps) * 125n;
  const stakingTok = mulDivFloor(dyIn, q, FEE_DENOM);
  const blackholeTok = mulDivFloor(dyIn, q, FEE_DENOM);
  const dMinus6q = FEE_DENOM - 6n * q;
  const dyPriced = mulDivFloor(dyIn, dMinus6q, FEE_DENOM);
  if (dyPriced <= 0n) return null;

  const dxGross = mulDivFloor(x0, dyPriced, y0 + dyPriced);
  if (dxGross <= 0n || dxGross >= x0) return null;

  const creatorXlm = mulDivFloor(dxGross, q, dMinus6q);
  const routerBase = mulDivFloor(dxGross, q, dMinus6q);
  const routerXlm = mulDivFloor(routerBase, BigInt(100 - discPct), 100n);
  const userXlmOut = dxGross - creatorXlm - routerXlm;
  if (userXlmOut <= 0n) return null;

  const impactBps = Number(mulDivFloor(dyPriced, 10_000n, y0 + dyPriced));
  return {
    stakingTok,
    blackholeTok,
    creatorXlm,
    routerXlm,
    userXlmOut,
    priceImpactBps: impactBps,
  };
}

export function computeLotMultiplier(ageSecs: number): number {
  const clamped = Math.max(0, Math.min(ageSecs, MATURITY_SECS));
  return 1.0 + (2.0 * clamped) / MATURITY_SECS;
}

export function computeHolderDiscountPct(warmedStrnSp: bigint, hasActiveXlm: boolean): number {
  let spDisc = 0;
  if (warmedStrnSp >= SP_TIER_TITAN) spDisc = 30;
  else if (warmedStrnSp >= SP_TIER_RING) spDisc = 20;
  else if (warmedStrnSp >= SP_TIER_ORBIT) spDisc = 10;
  return spDisc + (hasActiveXlm ? 5 : 0);
}

/** Formats 7-decimal stroops cleanly without float rounding error. */
export function formatStroops(amount: bigint, maxDecimals = 4): string {
  const neg = amount < 0n;
  const abs = neg ? -amount : amount;
  const whole = abs / STROOP;
  const frac = abs % STROOP;
  const wholeStr = whole.toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  if (maxDecimals <= 0 || frac === 0n) {
    return `${neg ? "-" : ""}${wholeStr}`;
  }
  const fracPadded = frac.toString().padStart(DECIMALS, "0").slice(0, maxDecimals).replace(/0+$/, "");
  return fracPadded.length > 0 ? `${neg ? "-" : ""}${wholeStr}.${fracPadded}` : `${neg ? "-" : ""}${wholeStr}`;
}

/** Parses human decimal token input into 7-decimal stroop bigint. */
export function parseStroops(input: string): bigint {
  const clean = input.replace(/,/g, "").trim();
  if (!clean || !/^\d+(\.\d+)?$/.test(clean)) return 0n;
  const [wholePart, fracPart = ""] = clean.split(".");
  const fracPadded = fracPart.slice(0, DECIMALS).padEnd(DECIMALS, "0");
  return BigInt(wholePart) * STROOP + BigInt(fracPadded);
}
