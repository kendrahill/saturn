#![no_std]

//! Saturn Protocol Deterministic `#![no_std]` Fixed-Point Mathematics & Locked Constants.
//!
//! All arithmetic is strictly integer-only (zero floating-point instructions for Soroban WASM)
//! with 256-bit intermediate products to guarantee zero overflow across bonding curves,
//! `FEE_DENOM = 10_000_000` AMM swaps, Padé (2,2) exponential decay, and Dual-Accumulator `SP`.

// ============================================================================
// Locked Protocol Constants (SATURN_MASTER_PLAN.md v2.1)
// ============================================================================

pub const DECIMALS: u32 = 7;
pub const STROOP: i128 = 10_000_000;

/// Exact AMM fee denominator: 1 bps = 1_000 units; 12.5% of F_bps = F_bps * 125 (exact integer).
pub const FEE_DENOM: i128 = 10_000_000;
pub const BPS_DENOM: i128 = 10_000;

pub const SCALE_12: i128 = 1_000_000_000_000;
pub const SCALE_18: i128 = 1_000_000_000_000_000_000;

// Time constants (seconds)
pub const YEAR_SECS: u64 = 31_536_000;
pub const DAY_SECS: u64 = 86_400;
pub const WEEK_SECS: u64 = 604_800;
pub const EPOCH_SECS: u64 = 1_209_600; // 14 days
pub const MATURITY_SECS: u64 = 63_072_000; // 730 days (2 years)
pub const WARMUP_SECS: u64 = 259_200; // 72 hours
pub const POWER_DOWN_SECS: u64 = 259_200; // 72 hours

pub const MAX_LOTS: u32 = 53;
pub const MAX_PENDING_POWER_DOWNS: u32 = 8;

/// Fast stream exponential decay denominator: 30 days = 2_592_000 s (3.3333%/day, ~20.4d half-life).
pub const FAST_DECAY_DENOM: u64 = 2_592_000;
/// Annual 12% decay rate lambda = -ln(0.88) * 10^12 = 127_833_371_510.
pub const LAMBDA_ANNUAL_12: i128 = 127_833_371_510;
/// e^(-1) * 10^12 = 367_879_441_171.
pub const EXP_NEG_1_SCALED_12: i128 = 367_879_441_171;
/// e^(-0.1) * 10^12 = 904_837_418_036.
pub const EXP_NEG_01_SCALED_12: i128 = 904_837_418_036;

// Governance timelock & hardcoded protocol fee ceilings
pub const MIN_TIMELOCK_SECS: u64 = 172_800; // 48 hours
pub const MAX_TIMELOCK_SECS: u64 = 259_200; // 72 hours
pub const MAX_CURVE_FEE_BPS: u32 = 200;
pub const MAX_AMM_FEE_BPS: u32 = 100;
pub const MIN_AMM_LAUNCHPAD_FEE_BPS: u32 = 30;
pub const DEFAULT_AMM_LAUNCHPAD_FEE_BPS: u32 = 50;
pub const STD_AMM_FEE_BPS: u32 = 30;
pub const MAX_MARKETPLACE_FEE_BPS: u32 = 500;

// Buyback sandwich guards
pub const FEE_ROUTER_FLUSH_COOLDOWN_SECS: u64 = 600; // 10 minutes
pub const POST_GRAD_FLUSH_COOLDOWN_SECS: u64 = 900; // 15 minutes
pub const BUYBACK_MAX_RESERVE_BPS: i128 = 50; // 0.50% of XLM reserve
pub const TWAP_SLIPPAGE_BPS: i128 = 200; // 2.00%

// TWAP ring buffer
pub const TWAP_SLOTS: u32 = 16;
pub const TWAP_MIN_SPACING_SECS: u64 = 120;
pub const TWAP_WINDOW_SECS: u64 = 1_800; // 30 minutes

// TTL bump constants (ledgers; ~5s/ledger -> 17_280/day)
pub const INSTANCE_LIFETIME_THRESHOLD: u32 = 120_960; // ~7 days
pub const INSTANCE_BUMP_AMOUNT: u32 = 518_400; // ~30 days
pub const PERSISTENT_LIFETIME_THRESHOLD: u32 = 259_200; // ~15 days
pub const PERSISTENT_BUMP_AMOUNT: u32 = 518_400; // ~30 days

// Standard Launchpad Token (1,000,000,000 TOK, decimals = 7)
pub const STD_TOTAL_SUPPLY: i128 = 10_000_000_000_000_000;
pub const STD_T_CURVE: i128 = 5_000_000_000_000_000;
pub const STD_T_AMM: i128 = 1_500_000_000_000_000;
pub const STD_T_STAKING: i128 = 3_000_000_000_000_000;
pub const STD_T_VESTING: i128 = 500_000_000_000_000;
pub const STD_X_TARGET: i128 = 300_000_000_000; // 30,000 XLM net
pub const STD_GRAD_FEE_ROUTER: i128 = 4_000_000_000; // 400 XLM
pub const STD_GRAD_FEE_CREATOR: i128 = 2_000_000_000; // 200 XLM
pub const STD_X_AMM: i128 = 294_000_000_000; // 29,400 XLM
pub const STD_X0: i128 = 132_352_941_177; // Ceiling-safe virtual XLM reserve
pub const STD_Y0: i128 = 7_205_882_352_950_000; // Ceiling-safe virtual Token reserve
pub const STD_MIN_EFFECTIVE_SP: i128 = 10_000_000_000_000; // 0.1% of 1B = 1,000,000 TOK

// Flagship STRN Token (21,000,000 STRN, decimals = 7)
pub const STRN_TOTAL_SUPPLY: i128 = 210_000_000_000_000;
pub const STRN_T_CURVE: i128 = 80_000_000_000_000;
pub const STRN_T_AMM: i128 = 30_000_000_000_000;
pub const STRN_T_STAKING: i128 = 50_000_000_000_000;
pub const STRN_T_VESTING: i128 = 50_000_000_000_000;
pub const STRN_X_TARGET: i128 = 500_000_000_000; // 50,000 XLM net
pub const STRN_GRAD_FEE_ROUTER: i128 = 0;
pub const STRN_GRAD_FEE_CREATOR: i128 = 0;
pub const STRN_X_AMM: i128 = 500_000_000_000; // 50,000 XLM
pub const STRN_X0: i128 = 300_000_000_000;
pub const STRN_Y0: i128 = 128_000_000_000_000;
pub const STRN_MIN_EFFECTIVE_SP: i128 = 210_000_000_000; // 0.1% of 21M = 21,000 STRN

pub const VESTING_WEEKS: u64 = 20;
pub const LAUNCH_CREATION_FEE_XLM: i128 = 500_000_000; // 50 XLM
pub const CUSTOM_TOKEN_FEE_XLM: i128 = 750_000_000; // 75 XLM
pub const TOKEN_LOCKER_FEE_XLM: i128 = 250_000_000; // 25 XLM

// Holder discount thresholds (in SP stroops)
pub const SP_TIER_ORBIT: i128 = 10_000_000_000; // 1,000 SP
pub const SP_TIER_RING: i128 = 100_000_000_000; // 10,000 SP
pub const SP_TIER_TITAN: i128 = 500_000_000_000; // 50,000 SP

// ============================================================================
// Overflow-Safe 256-Bit Unsigned Arithmetic (mul_div_floor & mul_div_ceil)
// ============================================================================

/// Exact 256-bit unsigned product of two `u128` values: `(hi, lo)`.
#[inline]
pub fn mul_wide_u128(a: u128, b: u128) -> (u128, u128) {
    let a_lo = a as u64 as u128;
    let a_hi = a >> 64;
    let b_lo = b as u64 as u128;
    let b_hi = b >> 64;

    let ll = a_lo * b_lo;
    let lh = a_lo * b_hi;
    let hl = a_hi * b_lo;
    let hh = a_hi * b_hi;

    let mid = (ll >> 64) + (lh & 0xffff_ffff_ffff_ffff) + (hl & 0xffff_ffff_ffff_ffff);
    let lo = (ll & 0xffff_ffff_ffff_ffff) | (mid << 64);
    let hi = hh + (lh >> 64) + (hl >> 64) + (mid >> 64);
    (hi, lo)
}

/// Exact division of a 256-bit unsigned integer `(hi, lo)` by `denom: u128`.
/// Returns `Some((quotient_u128, remainder_u128))` if the quotient fits in `u128`, else `None`.
pub fn div_rem_u256_by_u128(hi: u128, lo: u128, denom: u128) -> Option<(u128, u128)> {
    if denom == 0 || hi >= denom {
        return None;
    }
    if hi == 0 {
        return Some((lo / denom, lo % denom));
    }

    // Binary long division over 128 bits of `lo` starting from remainder = `hi`.
    // Since `hi < denom`, the resulting quotient strictly fits in `u128`.
    let mut rem = hi;
    let mut quot: u128 = 0;

    let mut i = 128u32;
    while i > 0 {
        i -= 1;
        let bit = (lo >> i) & 1;
        let carry = rem >> 127;
        rem = (rem << 1) | bit;
        quot <<= 1;
        if carry != 0 || rem >= denom {
            rem = rem.wrapping_sub(denom);
            quot |= 1;
        }
    }

    Some((quot, rem))
}

/// Computes `floor(a * b / denom)` for non-negative `i128` using exact 256-bit intermediates.
/// Panics on negative inputs, zero denominator, or `i128` overflow.
#[inline]
pub fn mul_div_floor(a: i128, b: i128, denom: i128) -> i128 {
    assert!(a >= 0 && b >= 0 && denom > 0, "mul_div_floor: invalid args");
    if a == 0 || b == 0 {
        return 0;
    }
    let (hi, lo) = mul_wide_u128(a as u128, b as u128);
    let (q, _) = div_rem_u256_by_u128(hi, lo, denom as u128).expect("mul_div_floor: overflow");
    assert!(q <= i128::MAX as u128, "mul_div_floor: i128 overflow");
    q as i128
}

/// Computes `ceil(a * b / denom)` for non-negative `i128` using exact 256-bit intermediates.
/// Panics on negative inputs, zero denominator, or `i128` overflow.
#[inline]
pub fn mul_div_ceil(a: i128, b: i128, denom: i128) -> i128 {
    assert!(a >= 0 && b >= 0 && denom > 0, "mul_div_ceil: invalid args");
    if a == 0 || b == 0 {
        return 0;
    }
    let (hi, lo) = mul_wide_u128(a as u128, b as u128);
    let (q, r) = div_rem_u256_by_u128(hi, lo, denom as u128).expect("mul_div_ceil: overflow");
    let q_adj = if r > 0 {
        q.checked_add(1).expect("mul_div_ceil: overflow")
    } else {
        q
    };
    assert!(q_adj <= i128::MAX as u128, "mul_div_ceil: i128 overflow");
    q_adj as i128
}

/// Computes `floor(a * b / denom)` where `a` may be signed (`i128`), `b >= 0`, `denom > 0`.
/// Rounds toward zero (truncating) for negative `a` to keep signed alpha deltas symmetrical.
#[inline]
pub fn mul_div_signed(a: i128, b: i128, denom: i128) -> i128 {
    assert!(b >= 0 && denom > 0, "mul_div_signed: invalid args");
    if a == 0 || b == 0 {
        return 0;
    }
    let neg = a < 0;
    let abs_a = a.unsigned_abs();
    let (hi, lo) = mul_wide_u128(abs_a, b as u128);
    let (q, _) = div_rem_u256_by_u128(hi, lo, denom as u128).expect("mul_div_signed: overflow");
    if neg {
        assert!(q <= i128::MAX as u128, "mul_div_signed: i128 overflow");
        -(q as i128)
    } else {
        assert!(q <= i128::MAX as u128, "mul_div_signed: i128 overflow");
        q as i128
    }
}

/// Integer square root `floor(sqrt(n))` for `n >= 0`.
pub fn isqrt(n: i128) -> i128 {
    assert!(n >= 0, "isqrt: negative input");
    if n < 2 {
        return n;
    }
    let un = n as u128;
    let mut x = 1u128 << ((128 - un.leading_zeros()).div_ceil(2));
    loop {
        let next = (x + un / x) >> 1;
        if next >= x {
            return x as i128;
        }
        x = next;
    }
}

// ============================================================================
// Deterministic Padé (2,2) Exponential Decay (10^12-Scaled)
// ============================================================================

/// Computes `e^(-u) * 10^12` via Padé (2,2) rational approximation:
/// `e^(-u) ≈ (12 - 6u + u^2) / (12 + 6u + u^2)`, where `u_scaled_12 = u * 10^12`.
/// Accurate to `< 5e-8` for `u <= 0.15`.
#[inline]
pub fn pade_exp_neg_12(u_scaled_12: i128) -> i128 {
    assert!(u_scaled_12 >= 0, "pade_exp_neg_12: negative u");
    if u_scaled_12 == 0 {
        return SCALE_12;
    }
    let twelve = 12 * SCALE_12;
    let six_u = 6 * u_scaled_12;
    let u_sq = mul_div_floor(u_scaled_12, u_scaled_12, SCALE_12);
    let num = twelve - six_u + u_sq;
    let den = twelve + six_u + u_sq;
    if num <= 0 {
        return 0;
    }
    mul_div_floor(num, SCALE_12, den)
}

/// Decays `unreleased_reserve` at exactly `12% / year` over `dt_secs`.
/// Returns `(new_reserve, released_amount)` where `released_amount = reserve - new_reserve`.
pub fn decay_annual_12pct(reserve: i128, dt_secs: u64) -> (i128, i128) {
    assert!(reserve >= 0, "decay_annual_12pct: negative reserve");
    if reserve == 0 || dt_secs == 0 {
        return (reserve, 0);
    }

    let mut cur = reserve;
    let full_years = dt_secs / YEAR_SECS;
    let rem_secs = dt_secs % YEAR_SECS;

    // Loop `cur = cur * 88 / 100` for each full year (matches SATURN_MASTER_PLAN §5.1).
    let mut y = 0;
    while y < full_years && cur > 0 {
        cur = mul_div_floor(cur, 88, 100);
        y += 1;
    }

    if rem_secs > 0 && cur > 0 {
        // u = lambda * rem_secs / YEAR_SECS (scaled by 10^12); max u ~ 0.12783
        let u_12 = mul_div_floor(rem_secs as i128, LAMBDA_ANNUAL_12, YEAR_SECS as i128);
        let factor_12 = pade_exp_neg_12(u_12);
        cur = mul_div_floor(cur, factor_12, SCALE_12);
    }

    let released = reserve - cur;
    (cur, released)
}

/// Decays `active_fast_reserve_12` (already scaled by `10^12`) at `3.33%/day`
/// (`lambda_fast = 1 / 2_592_000 s^-1`) over `dt_secs`.
/// Returns `(new_fast_reserve_12, released_scaled_12)`.
pub fn decay_fast_stream_12(reserve_12: i128, dt_secs: u64) -> (i128, i128) {
    assert!(reserve_12 >= 0, "decay_fast_stream_12: negative reserve");
    if reserve_12 == 0 || dt_secs == 0 {
        return (reserve_12, 0);
    }

    let mut cur = reserve_12;
    let full_30d = dt_secs / FAST_DECAY_DENOM;
    let mut rem_secs = dt_secs % FAST_DECAY_DENOM;

    // After 45 full 30-day chunks (e^-45 < 3e-20), reserve is effectively 0.
    if full_30d >= 45 {
        return (0, reserve_12);
    }

    let mut c = 0;
    while c < full_30d && cur > 0 {
        cur = mul_div_floor(cur, EXP_NEG_1_SCALED_12, SCALE_12);
        c += 1;
    }

    // Step in 3-day chunks (u = 0.1) so the final Padé (2,2) remainder has u < 0.1 (error < 1.4e-8).
    let chunk_3d = FAST_DECAY_DENOM / 10; // 259_200 s
    while rem_secs >= chunk_3d && cur > 0 {
        cur = mul_div_floor(cur, EXP_NEG_01_SCALED_12, SCALE_12);
        rem_secs -= chunk_3d;
    }

    if rem_secs > 0 && cur > 0 {
        let u_12 = mul_div_floor(rem_secs as i128, SCALE_12, FAST_DECAY_DENOM as i128);
        let factor_12 = pade_exp_neg_12(u_12);
        cur = mul_div_floor(cur, factor_12, SCALE_12);
    }

    let released_12 = reserve_12 - cur;
    (cur, released_12)
}

// ============================================================================
// Bonding Curve Exact Ceiling-Safe Math (SATURN_MASTER_PLAN §4.2)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveBuyQuote {
    pub dx_accepted_net: i128,
    pub creator_xlm: i128,
    pub buyback_xlm: i128,
    pub router_xlm: i128,
    pub user_xlm_paid: i128,
    pub xlm_refunded: i128,
    pub y_new: i128,
    pub tokens_out: i128,
    pub will_graduate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveSellQuote {
    pub x_new: i128,
    pub dx_gross: i128,
    pub creator_xlm: i128,
    pub buyback_xlm: i128,
    pub router_xlm: i128,
    pub user_xlm_out: i128,
}

/// Computes exact ceiling-safe bonding curve buy with partial-fill & excess refund at `x_target`.
/// Fee split (`100 bps` total): `50 bps` FeeRouter (with `disc_pct` in `0..=35`), `30 bps` Creator,
/// `20 bps` Post-Grad Buyback Buffer.
pub fn quote_curve_buy(
    x_cur: i128,
    y_cur: i128,
    x_raised: i128,
    x_target: i128,
    max_xlm_in: i128,
    disc_pct: u32,
) -> Option<CurveBuyQuote> {
    if max_xlm_in <= 0 || x_cur <= 0 || y_cur <= 0 || x_raised >= x_target || disc_pct > 35 {
        return None;
    }

    let disc = disc_pct as i128;
    // Effective user payment factor for a base gross amount G is:
    // G_eff = G - floor(floor(G * 50 / 10000) * disc / 100)
    // First compute base fee breakdown on full max_xlm_in assuming no partial fill.
    // To keep exact consistency with `disc_pct`, we treat `max_xlm_in` as the buyer's XLM budget:
    // Max net curve contribution from `max_xlm_in`:
    // Without discount: router_base = 50 bps, creator = 30 bps, buyback = 20 bps => net = 9900 bps.
    // With discount `d%` on router_base: user pays `10000 - 0.5*d` bps per `10000` gross, so
    // `G_from_budget = floor(max_xlm_in * 20000 / (20000 - disc))` is the base gross equivalent.
    let gross_equiv = mul_div_floor(max_xlm_in, 20_000, 20_000 - disc);
    let router_base_full = mul_div_floor(gross_equiv, 50, BPS_DENOM);
    let creator_full = mul_div_floor(gross_equiv, 30, BPS_DENOM);
    let buyback_full = mul_div_floor(gross_equiv, 20, BPS_DENOM);
    let router_actual_full = mul_div_floor(router_base_full, 100 - disc, 100);
    let dx_net_full = gross_equiv - router_base_full - creator_full - buyback_full;

    let remaining = x_target - x_raised;
    let (dx_accepted_net, creator_xlm, buyback_xlm, router_xlm, will_graduate) =
        if dx_net_full >= remaining {
            // Partial-fill to exact `remaining = x_target - x_raised`.
            let dx_acc = remaining;
            let dx_gross_req = mul_div_ceil(dx_acc, BPS_DENOM, 9_900);
            let r_base = mul_div_floor(dx_gross_req, 50, BPS_DENOM);
            let c_fee = mul_div_floor(dx_gross_req, 30, BPS_DENOM);
            let b_fee = mul_div_floor(dx_gross_req, 20, BPS_DENOM);
            let mut r_act = mul_div_floor(r_base, 100 - disc, 100);
            let cost = dx_acc + c_fee + b_fee + r_act;
            if cost > max_xlm_in {
                // At most 1 stroop rounding difference from ceil; trim router share so cost <= max_xlm_in.
                let diff = cost - max_xlm_in;
                if diff <= r_act {
                    r_act -= diff;
                } else {
                    // Budget actually insufficient to hit target after exact ceil fees -> non-graduating fill.
                    let cost_full = dx_net_full + creator_full + buyback_full + router_actual_full;
                    let adj_net = if cost_full > max_xlm_in {
                        dx_net_full - (cost_full - max_xlm_in)
                    } else {
                        dx_net_full
                    };
                    if adj_net <= 0 {
                        return None;
                    }
                    let y_new = mul_div_ceil(x_cur, y_cur, x_cur + adj_net);
                    let tokens_out = y_cur - y_new;
                    if tokens_out <= 0 {
                        return None;
                    }
                    let paid = adj_net + creator_full + buyback_full + router_actual_full;
                    return Some(CurveBuyQuote {
                        dx_accepted_net: adj_net,
                        creator_xlm: creator_full,
                        buyback_xlm: buyback_full,
                        router_xlm: router_actual_full,
                        user_xlm_paid: paid,
                        xlm_refunded: max_xlm_in - paid,
                        y_new,
                        tokens_out,
                        will_graduate: false,
                    });
                }
            }
            (dx_acc, c_fee, b_fee, r_act, true)
        } else {
            let cost = dx_net_full + creator_full + buyback_full + router_actual_full;
            let adj_net = if cost > max_xlm_in {
                dx_net_full - (cost - max_xlm_in)
            } else {
                dx_net_full
            };
            if adj_net <= 0 {
                return None;
            }
            (
                adj_net,
                creator_full,
                buyback_full,
                router_actual_full,
                false,
            )
        };

    let y_new = mul_div_ceil(x_cur, y_cur, x_cur + dx_accepted_net);
    let tokens_out = y_cur - y_new;
    if tokens_out <= 0 {
        return None;
    }

    let user_xlm_paid = dx_accepted_net + creator_xlm + buyback_xlm + router_xlm;
    if user_xlm_paid > max_xlm_in {
        return None;
    }

    Some(CurveBuyQuote {
        dx_accepted_net,
        creator_xlm,
        buyback_xlm,
        router_xlm,
        user_xlm_paid,
        xlm_refunded: max_xlm_in - user_xlm_paid,
        y_new,
        tokens_out,
        will_graduate,
    })
}

/// Computes exact ceiling-safe bonding curve sell (`dy_in` tokens -> XLM after `1.00%` fee).
pub fn quote_curve_sell(
    x_cur: i128,
    y_cur: i128,
    x_raised: i128,
    dy_in: i128,
    disc_pct: u32,
) -> Option<CurveSellQuote> {
    if dy_in <= 0 || x_cur <= 0 || y_cur <= 0 || x_raised <= 0 || disc_pct > 35 {
        return None;
    }
    let x_new = mul_div_ceil(x_cur, y_cur, y_cur + dy_in);
    let dx_gross = x_cur - x_new;
    if dx_gross <= 0 || dx_gross > x_raised {
        return None;
    }

    let disc = disc_pct as i128;
    let router_base = mul_div_floor(dx_gross, 50, BPS_DENOM);
    let creator_xlm = mul_div_floor(dx_gross, 30, BPS_DENOM);
    let buyback_xlm = mul_div_floor(dx_gross, 20, BPS_DENOM);
    let router_xlm = mul_div_floor(router_base, 100 - disc, 100);
    let user_xlm_out = dx_gross - creator_xlm - buyback_xlm - router_xlm;
    if user_xlm_out <= 0 {
        return None;
    }

    Some(CurveSellQuote {
        x_new,
        dx_gross,
        creator_xlm,
        buyback_xlm,
        router_xlm,
        user_xlm_out,
    })
}

// ============================================================================
// SaturnAMM Exact Two-Sided Swap Math (FEE_DENOM = 10_000_000)
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchpadBuySwap {
    pub user_xlm_paid: i128,
    pub creator_xlm: i128,
    pub router_xlm: i128,
    pub dx_into_pool: i128,
    pub dy_gross: i128,
    pub staking_tok: i128,
    pub blackhole_tok: i128,
    pub user_tok_out: i128,
    pub x1: i128,
    pub y1: i128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchpadSellSwap {
    pub staking_tok: i128,
    pub blackhole_tok: i128,
    pub dy_into_pool: i128,
    pub dx_gross: i128,
    pub creator_xlm: i128,
    pub router_xlm: i128,
    pub user_xlm_out: i128,
    pub x1: i128,
    pub y1: i128,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StandardSwap {
    pub user_amount_paid: i128,
    pub router_fee: i128,
    pub amount_into_pool: i128,
    pub amount_out: i128,
    pub reserve_in_new: i128,
    pub reserve_out_new: i128,
}

/// Exact SaturnAMM Launchpad Pool BUY (`dx_in` XLM -> `TOKEN`) using `FEE_DENOM = 10_000_000`.
pub fn amm_launchpad_buy(
    x0: i128,
    y0: i128,
    dx_in: i128,
    fee_bps: u32,
    disc_pct: u32,
) -> Option<LaunchpadBuySwap> {
    if x0 <= 0
        || y0 <= 0
        || dx_in <= 0
        || fee_bps < MIN_AMM_LAUNCHPAD_FEE_BPS
        || fee_bps > MAX_AMM_FEE_BPS
        || disc_pct > 35
    {
        return None;
    }

    let q = (fee_bps as i128) * 125; // exact 12.5% of fee_bps in FEE_DENOM units
    let creator_xlm = mul_div_floor(dx_in, q, FEE_DENOM);
    let router_xlm_base = mul_div_floor(dx_in, q, FEE_DENOM);
    let router_xlm = mul_div_floor(router_xlm_base, 100 - (disc_pct as i128), 100);
    let user_xlm_paid = dx_in - (router_xlm_base - router_xlm);

    let dx_into_pool = dx_in - creator_xlm - router_xlm_base;
    let d_minus_6q = FEE_DENOM - 6 * q;
    let dx_priced = mul_div_floor(dx_in, d_minus_6q, FEE_DENOM);
    if dx_priced <= 0 {
        return None;
    }

    let dy_gross = mul_div_floor(y0, dx_priced, x0 + dx_priced);
    if dy_gross <= 0 || dy_gross >= y0 {
        return None;
    }

    let staking_tok = mul_div_floor(dy_gross, q, d_minus_6q);
    let blackhole_tok = mul_div_floor(dy_gross, q, d_minus_6q);
    let user_tok_out = dy_gross - staking_tok - blackhole_tok;
    if user_tok_out <= 0 {
        return None;
    }

    Some(LaunchpadBuySwap {
        user_xlm_paid,
        creator_xlm,
        router_xlm,
        dx_into_pool,
        dy_gross,
        staking_tok,
        blackhole_tok,
        user_tok_out,
        x1: x0 + dx_into_pool,
        y1: y0 - dy_gross,
    })
}

/// Exact SaturnAMM Launchpad Pool SELL (`dy_in` TOKEN -> XLM) using `FEE_DENOM = 10_000_000`.
pub fn amm_launchpad_sell(
    x0: i128,
    y0: i128,
    dy_in: i128,
    fee_bps: u32,
    disc_pct: u32,
) -> Option<LaunchpadSellSwap> {
    if x0 <= 0
        || y0 <= 0
        || dy_in <= 0
        || fee_bps < MIN_AMM_LAUNCHPAD_FEE_BPS
        || fee_bps > MAX_AMM_FEE_BPS
        || disc_pct > 35
    {
        return None;
    }

    let q = (fee_bps as i128) * 125;
    let staking_tok = mul_div_floor(dy_in, q, FEE_DENOM);
    let blackhole_tok = mul_div_floor(dy_in, q, FEE_DENOM);
    let dy_into_pool = dy_in - staking_tok - blackhole_tok;

    let d_minus_6q = FEE_DENOM - 6 * q;
    let dy_priced = mul_div_floor(dy_in, d_minus_6q, FEE_DENOM);
    if dy_priced <= 0 {
        return None;
    }

    let dx_gross = mul_div_floor(x0, dy_priced, y0 + dy_priced);
    if dx_gross <= 0 || dx_gross >= x0 {
        return None;
    }

    let creator_xlm = mul_div_floor(dx_gross, q, d_minus_6q);
    let router_xlm_base = mul_div_floor(dx_gross, q, d_minus_6q);
    let router_xlm = mul_div_floor(router_xlm_base, 100 - (disc_pct as i128), 100);
    let user_xlm_out = dx_gross - creator_xlm - router_xlm;
    if user_xlm_out <= 0 {
        return None;
    }

    Some(LaunchpadSellSwap {
        staking_tok,
        blackhole_tok,
        dy_into_pool,
        dx_gross,
        creator_xlm,
        router_xlm,
        user_xlm_out,
        x1: x0 - dx_gross,
        y1: y0 + dy_into_pool,
    })
}

/// Standard non-launchpad pool fixed `0.30%` swap (`25 bps` LP + `5 bps` FeeRouter).
pub fn amm_standard_swap(
    reserve_in: i128,
    reserve_out: i128,
    amount_in: i128,
    disc_pct: u32,
) -> Option<StandardSwap> {
    if reserve_in <= 0 || reserve_out <= 0 || amount_in <= 0 || disc_pct > 35 {
        return None;
    }
    let router_fee_base = mul_div_floor(amount_in, 5, BPS_DENOM);
    let router_fee = mul_div_floor(router_fee_base, 100 - (disc_pct as i128), 100);
    let user_amount_paid = amount_in - (router_fee_base - router_fee);
    let amount_into_pool = amount_in - router_fee_base;
    let amount_priced = mul_div_floor(amount_in, 9_970, BPS_DENOM);
    if amount_priced <= 0 {
        return None;
    }
    let amount_out = mul_div_floor(reserve_out, amount_priced, reserve_in + amount_priced);
    if amount_out <= 0 || amount_out >= reserve_out {
        return None;
    }

    Some(StandardSwap {
        user_amount_paid,
        router_fee,
        amount_into_pool,
        amount_out,
        reserve_in_new: reserve_in + amount_into_pool,
        reserve_out_new: reserve_out - amount_out,
    })
}

// ============================================================================
// Dual-Accumulator Stake Power (SP) Math
// ============================================================================

/// Returns the integer-exact scaled affine parameters `(alpha_scaled, beta_scaled)`
/// for an unmatured lot of `amount` staked at relative timestamp `staked_at_rel`, such that:
/// `SP(t_rel) = (alpha_scaled + beta_scaled * t_rel) / MATURITY_SECS`.
#[inline]
pub fn lot_affine_params(amount: i128, staked_at_rel: u64) -> (i128, i128) {
    assert!(amount >= 0, "lot_affine_params: negative amount");
    let t_mat = MATURITY_SECS as i128;
    let two_t0 = 2i128 * (staked_at_rel as i128);
    let alpha_scaled = amount * (t_mat - two_t0);
    let beta_scaled = 2i128 * amount;
    (alpha_scaled, beta_scaled)
}

/// Evaluates `SP` of an unmatured lot (or aggregate active `total_alpha`, `total_beta`) at `t_rel`.
#[inline]
pub fn eval_affine_sp(alpha_scaled: i128, beta_scaled: i128, t_rel: u64) -> i128 {
    let num = alpha_scaled + beta_scaled * (t_rel as i128);
    if num <= 0 {
        0
    } else {
        num / (MATURITY_SECS as i128)
    }
}

/// Evaluates exact `SP` of a single lot at timestamp `now` (capped at `3.0x` at `MATURITY_SECS`).
#[inline]
pub fn lot_sp_at(amount: i128, staked_at: u64, now: u64) -> i128 {
    if amount <= 0 {
        return 0;
    }
    let age = now.saturating_sub(staked_at).min(MATURITY_SECS);
    // SP = amount * (T + 2*age) / T
    mul_div_floor(
        amount,
        (MATURITY_SECS as i128) + 2i128 * (age as i128),
        MATURITY_SECS as i128,
    )
}

/// Computes exact Dual-Accumulator reward for an active affine position `(alpha_scaled, beta_scaled)`
/// across accumulator deltas `(di0, di1)` where `I_0`, `I_1` are scaled by `SCALE_18`.
#[inline]
pub fn dual_acc_reward(alpha_scaled: i128, beta_scaled: i128, di0: i128, di1: i128) -> i128 {
    assert!(di0 >= 0 && di1 >= 0, "dual_acc_reward: negative delta");
    if di0 == 0 && di1 == 0 {
        return 0;
    }
    let denom = (MATURITY_SECS as i128) * SCALE_18;
    // Note: alpha_scaled can be negative when staked_at_rel > MATURITY_SECS / 2,
    // while `alpha_scaled * di0 + beta_scaled * di1 >= 0` is guaranteed because t_mid >= staked_at_rel.
    // Compute both terms divided by `MATURITY_SECS` first (retaining 10^18 precision), then sum and divide by SCALE_18.
    let t_mat = MATURITY_SECS as i128;
    let term0 = mul_div_signed(alpha_scaled, di0, t_mat);
    let term1 = mul_div_signed(beta_scaled, di1, t_mat);
    let total_18 = term0 + term1;
    let _ = denom;
    if total_18 <= 0 {
        0
    } else {
        total_18 / SCALE_18
    }
}

/// Holder discount percentage (`0..=35`) from utility-warmed `STRN` `SP` and live `.xlm` flag.
#[inline]
pub fn compute_holder_discount_pct(warmed_strn_sp: i128, has_active_xlm_domain: bool) -> u32 {
    let sp_disc = if warmed_strn_sp >= SP_TIER_TITAN {
        30
    } else if warmed_strn_sp >= SP_TIER_RING {
        20
    } else if warmed_strn_sp >= SP_TIER_ORBIT {
        10
    } else {
        0
    };
    let xlm_disc = if has_active_xlm_domain { 5 } else { 0 };
    sp_disc + xlm_disc
}

// ============================================================================
// Unit & Invariant Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mul_div_u256_boundaries() {
        let a = i128::MAX / 2;
        let b = SCALE_18;
        assert_eq!(mul_div_floor(a, b, b), a);
        assert_eq!(mul_div_ceil(a, b, b), a);

        assert_eq!(mul_div_floor(10, 1, 3), 3);
        assert_eq!(mul_div_ceil(10, 1, 3), 4);
        assert_eq!(mul_div_ceil(9, 1, 3), 3);
    }

    #[test]
    fn test_std_curve_zero_stroop_overflow_and_exact_price_continuity() {
        // Buying the entire 30,000 XLM net target in a single step must output <= STD_T_CURVE
        // with exact 0 stroop overflow!
        let y_end = mul_div_ceil(STD_X0, STD_Y0, STD_X0 + STD_X_TARGET);
        let tokens_sold = STD_Y0 - y_end;
        assert!(
            tokens_sold <= STD_T_CURVE,
            "overflow: {} > {}",
            tokens_sold,
            STD_T_CURVE
        );
        assert_eq!(tokens_sold, STD_T_CURVE);

        // Verify P_end == P_amm within 3e-10%
        // P_end = (STD_X0 + STD_X_TARGET) / y_end vs P_amm = STD_X_AMM / STD_T_AMM
        let p_end_18 = mul_div_floor(STD_X0 + STD_X_TARGET, SCALE_18, y_end);
        let p_amm_18 = mul_div_floor(STD_X_AMM, SCALE_18, STD_T_AMM);
        let diff = (p_end_18 - p_amm_18).abs();
        assert!(
            diff * 1_000_000_000 < p_amm_18,
            "price gap too large: p_end={}, p_amm={}",
            p_end_18,
            p_amm_18
        );
    }

    #[test]
    fn test_strn_curve_integer_exact_graduation() {
        let y_end = mul_div_ceil(STRN_X0, STRN_Y0, STRN_X0 + STRN_X_TARGET);
        let tokens_sold = STRN_Y0 - y_end;
        assert_eq!(tokens_sold, STRN_T_CURVE);

        let p_end_18 = mul_div_floor(STRN_X0 + STRN_X_TARGET, SCALE_18, y_end);
        let p_amm_18 = mul_div_floor(STRN_X_AMM, SCALE_18, STRN_T_AMM);
        assert_eq!(p_end_18, p_amm_18);
    }

    #[test]
    fn test_pade_annual_decay_time_additivity() {
        let seed = STD_T_STAKING; // 300,000,000 TOK

        // 1-shot 1 year
        let (res_1y, rel_1y) = decay_annual_12pct(seed, YEAR_SECS);
        assert_eq!(res_1y, mul_div_floor(seed, 88, 100));

        // 365 daily steps
        let mut res_daily = seed;
        let mut rel_daily = 0i128;
        for _ in 0..365 {
            let (next, r) = decay_annual_12pct(res_daily, DAY_SECS);
            res_daily = next;
            rel_daily += r;
        }
        let diff = (rel_1y - rel_daily).abs();
        // < 0.0001% tolerance (1e-6)
        assert!(
            diff * 1_000_000 < rel_1y,
            "annual decay drift too large: 1y={}, daily={}, diff={}",
            rel_1y,
            rel_daily,
            diff
        );
    }

    #[test]
    fn test_fast_stream_decay_time_additivity() {
        // 10,000 TOK scaled by 10^12
        let seed_12 = 10_000 * STROOP * SCALE_12;
        let (_, rel_30d) = decay_fast_stream_12(seed_12, 30 * DAY_SECS);

        let mut cur = seed_12;
        let mut rel_daily = 0i128;
        for _ in 0..30 {
            let (next, r) = decay_fast_stream_12(cur, DAY_SECS);
            cur = next;
            rel_daily += r;
        }
        let diff = (rel_30d - rel_daily).abs();
        assert!(
            diff * 1_000_000 < rel_30d,
            "fast stream drift too large: 30d={}, daily={}, diff={}",
            rel_30d,
            rel_daily,
            diff
        );
    }

    #[test]
    fn test_amm_k_strictly_increases_all_fees_and_discounts() {
        let x0 = STD_X_AMM;
        let y0 = STD_T_AMM;
        let k0 = mul_wide_u128(x0 as u128, y0 as u128);

        for fee_bps in 30u32..=100u32 {
            for &disc in &[0u32, 5, 10, 15, 20, 25, 30, 35] {
                let buy = amm_launchpad_buy(x0, y0, 100 * STROOP, fee_bps, disc).unwrap();
                let k1 = mul_wide_u128(buy.x1 as u128, buy.y1 as u128);
                assert!(
                    k1 > k0,
                    "BUY k invariant failed at fee={} disc={}",
                    fee_bps,
                    disc
                );

                let sell = amm_launchpad_sell(x0, y0, 1_000_000 * STROOP, fee_bps, disc).unwrap();
                let k2 = mul_wide_u128(sell.x1 as u128, sell.y1 as u128);
                assert!(
                    k2 > k0,
                    "SELL k invariant failed at fee={} disc={}",
                    fee_bps,
                    disc
                );
            }
        }
    }

    #[test]
    fn test_dual_accumulator_exactness_with_negative_alpha() {
        // Lot staked at year 1.5 (t0_rel > MATURITY_SECS / 2 => alpha_scaled < 0)
        let t0_rel = 45_000_000u64;
        let amount = 50_000 * STROOP;
        let (alpha, beta) = lot_affine_params(amount, t0_rel);
        assert!(alpha < 0);

        // At t_mid = t0_rel + 10 days
        let t_mid = t0_rel + 10 * DAY_SECS;
        let sp_mid = eval_affine_sp(alpha, beta, t_mid);
        let expected_sp = lot_sp_at(amount, t0_rel, t_mid);
        assert!((sp_mid - expected_sp).abs() <= 1);

        let delta_r = 1_000 * STROOP;
        let di0 = mul_div_floor(delta_r, SCALE_18, sp_mid);
        let di1 = mul_div_floor(delta_r * (t_mid as i128), SCALE_18, sp_mid);
        let reward = dual_acc_reward(alpha, beta, di0, di1);
        assert!(
            (reward - delta_r).abs() <= 2,
            "reward={}, expected={}",
            reward,
            delta_r
        );
    }
}
