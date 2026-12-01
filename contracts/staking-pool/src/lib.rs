#![no_std]

//! Saturn StakingPool — Perpetual Decay (`12%/yr`) + Fast Exponential Stream (`3.33%/day`)
//! + 2-Year Dual-Accumulator Stake Power (`1.0x -> 3.0x`) + 3-Day LIFO Power Down.
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Deterministic `#![no_std]` `i128` Padé (2,2) decay for both `12%/yr` `unreleased_reserve`
//!   and `10^12`-scaled `3.33%/day` `active_fast_reserve`.
//! - `MIN_EFFECTIVE_SP` (`0.1%` of `T_total`) eliminates zero-division and `1-stroop` graduation snipes.
//! - Pre-transfer `sync_pool()` invariant ensures staked principal can never be swept as reward revenue.
//! - `fund_rewards_xlm()` swaps on `SaturnAMM` with `recipient = self` and lets `sync_pool()` sweep
//!   `bought_tokens + fee_tok` exactly once (zero re-entrancy, zero `2x` double-counting).
//! - `14-day` UTC epoch `StakeLot` compaction (`<= 53` entries, `< 4 KiB` XDR).
//! - Exact Dual-Accumulator linear boost (`I_0`, `I_1` + `53`-slot global maturity ring-buffer).
//! - `72h` utility warmup for fee discounts, AMM fee voting, and `SaturnDAO` governance.
//! - 3-day LIFO (`Newest-Lots-First`) Power Down (`<= 8` pending slots, zero rounding drift).

use saturn_math::{
    decay_annual_12pct, decay_fast_stream_12, dual_acc_reward, eval_affine_sp, lot_affine_params,
    lot_sp_at, mul_div_floor, DEFAULT_AMM_LAUNCHPAD_FEE_BPS, EPOCH_SECS, INSTANCE_BUMP_AMOUNT,
    INSTANCE_LIFETIME_THRESHOLD, MATURITY_SECS, MAX_AMM_FEE_BPS, MAX_LOTS,
    MAX_PENDING_POWER_DOWNS, MIN_AMM_LAUNCHPAD_FEE_BPS, PERSISTENT_BUMP_AMOUNT,
    PERSISTENT_LIFETIME_THRESHOLD, POWER_DOWN_SECS, SCALE_12, SCALE_18, WARMUP_SECS,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, BytesN,
    Env, IntoVal, Symbol, Val, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum StakingError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    InvalidAmount = 4,
    InsufficientSeedBalance = 5,
    InsufficientStakedBalance = 6,
    DaoVoteLocked = 7,
    MaxPendingPowerDowns = 8,
    NothingToWithdraw = 9,
    NothingToClaim = 10,
    InvalidFeeVote = 11,
    NoWarmedStakePower = 12,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PoolConfig {
    pub governance: Address,
    pub token: Address,
    pub xlm_token: Address,
    pub saturn_amm: Address,
    pub launchpad_factory: Address,
    pub saturn_dao: Option<Address>,
    pub min_effective_sp: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MaturingEntry {
    pub mat_epoch: u64,
    pub alpha: i128,
    pub beta: i128,
    pub amount: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlobalState {
    pub initialized: bool,
    pub pool_start_ts: u64,
    pub last_sync_ts: u64,
    pub last_processed_epoch: u64,
    pub total_staked_principal: i128,
    pub total_pending_power_downs: i128,
    pub total_matured_sp: i128,
    pub total_alpha: i128,
    pub total_beta: i128,
    pub acc_i0: i128,
    pub acc_i1: i128,
    pub unreleased_reserve: i128,
    pub active_fast_reserve_12: i128,
    pub fast_emitted_carry_12: i128,
    pub fast_reserve_backing: i128,
    pub unclaimed_rewards: i128,
    pub fee_vote_numerator: i128,
    pub fee_vote_denominator: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StakeLot {
    pub epoch: u64,
    pub amount: i128,
    pub staked_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PowerDown {
    pub amount: i128,
    pub unlock_at: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserStake {
    pub matured_amount: i128,
    pub lots: Vec<StakeLot>,
    pub last_i0: i128,
    pub last_i1: i128,
    pub pending_rewards: i128,
    pub pending_power_downs: Vec<PowerDown>,
    pub voted_fee_bps: u32,
    pub voted_sp_weight: i128,
    pub locked_until_proposal_end: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccSnapshot {
    pub i0: i128,
    pub i1: i128,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    Global,
    RingBuffer,
    EpochSnapshot(u64),
    User(Address),
}

fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
}

fn bump_persistent(env: &Env, key: &DataKey) {
    if env.storage().persistent().has(key) {
        env.storage().persistent().extend_ttl(
            key,
            PERSISTENT_LIFETIME_THRESHOLD,
            PERSISTENT_BUMP_AMOUNT,
        );
    }
}

#[inline]
fn lot_maturity_epoch(staked_at: u64) -> u64 {
    staked_at.saturating_add(MATURITY_SECS) / EPOCH_SECS
}

fn empty_ring(env: &Env) -> Vec<MaturingEntry> {
    let mut v = Vec::new(env);
    let zero = MaturingEntry {
        mat_epoch: 0,
        alpha: 0,
        beta: 0,
        amount: 0,
    };
    for _ in 0..MAX_LOTS {
        v.push_back(zero.clone());
    }
    v
}

#[contract]
pub struct StakingPool;

#[contractimpl]
impl StakingPool {
    /// Atomic constructor invoked by `LaunchpadFactory` (or deployer).
    #[allow(clippy::too_many_arguments)]
    pub fn __constructor(
        env: Env,
        governance: Address,
        token_addr: Address,
        xlm_token: Address,
        saturn_amm: Address,
        launchpad_factory: Address,
        min_effective_sp: i128,
    ) {
        assert!(min_effective_sp > 0, "min_effective_sp must be > 0");
        let cfg = PoolConfig {
            governance,
            token: token_addr,
            xlm_token,
            saturn_amm,
            launchpad_factory,
            saturn_dao: None,
            min_effective_sp,
        };
        let state = GlobalState {
            initialized: false,
            pool_start_ts: 0,
            last_sync_ts: 0,
            last_processed_epoch: 0,
            total_staked_principal: 0,
            total_pending_power_downs: 0,
            total_matured_sp: 0,
            total_alpha: 0,
            total_beta: 0,
            acc_i0: 0,
            acc_i1: 0,
            unreleased_reserve: 0,
            active_fast_reserve_12: 0,
            fast_emitted_carry_12: 0,
            fast_reserve_backing: 0,
            unclaimed_rewards: 0,
            fee_vote_numerator: 0,
            fee_vote_denominator: 0,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        env.storage().instance().set(&DataKey::Global, &state);
        env.storage()
            .instance()
            .set(&DataKey::RingBuffer, &empty_ring(&env));
        bump_instance(&env);
    }

    /// Initializes the staking pool with the `30%` genesis endowment atomically upon graduation.
    pub fn init_pool(env: Env, seed_amount: i128) -> Result<(), StakingError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env);
        cfg.launchpad_factory.require_auth();

        let mut g = Self::load_global(&env);
        if g.initialized {
            return Err(StakingError::AlreadyInitialized);
        }
        if seed_amount < 0 {
            return Err(StakingError::InvalidAmount);
        }
        let actual_bal =
            token::Client::new(&env, &cfg.token).balance(&env.current_contract_address());
        if actual_bal < seed_amount {
            return Err(StakingError::InsufficientSeedBalance);
        }

        let now = env.ledger().timestamp();
        g.initialized = true;
        g.pool_start_ts = now;
        g.last_sync_ts = now;
        g.last_processed_epoch = now / EPOCH_SECS;
        g.unreleased_reserve = seed_amount;
        env.storage().instance().set(&DataKey::Global, &g);

        env.events().publish(
            (symbol_short!("stake"), symbol_short!("init")),
            (cfg.token, seed_amount, now),
        );
        Ok(())
    }

    /// Registers `SaturnDAO` address (Governance only) so DAO voting can lock `power_down()`.
    pub fn set_saturn_dao(env: Env, saturn_dao: Address) -> Result<(), StakingError> {
        bump_instance(&env);
        let mut cfg = Self::load_config(&env);
        cfg.governance.require_auth();
        cfg.saturn_dao = Some(saturn_dao);
        env.storage().instance().set(&DataKey::Config, &cfg);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), StakingError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env);
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Core Sync, Reward Funding & Zero-Integration Sweep
    // ------------------------------------------------------------------------

    /// Advances emissions (`12%/yr` + `3.33%/day`), matures any crossed 14-day epoch slots,
    /// updates Dual-Accumulators (`I_0`, `I_1`), and sweeps any excess SEP-41 balance `50/50`.
    pub fn sync_pool(env: Env) -> Result<(), StakingError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);
        Self::sync_inner(&env, &cfg, &mut g, &mut ring);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);
        Ok(())
    }

    /// Permissionless direct TOKEN reward deposit (swept `50%` fast stream / `50%` perpetual).
    pub fn fund_rewards(env: Env, from: Address, amount: i128) -> Result<(), StakingError> {
        from.require_auth();
        bump_instance(&env);
        if amount <= 0 {
            return Err(StakingError::InvalidAmount);
        }
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);

        // Sync before transfer, pull tokens, then sweep excess cleanly
        Self::sync_inner(&env, &cfg, &mut g, &mut ring);
        token::Client::new(&env, &cfg.token).transfer(&from, &env.current_contract_address(), &amount);
        Self::sweep_excess(&env, &cfg, &mut g);

        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);
        env.events()
            .publish((symbol_short!("stake"), symbol_short!("fund")), (from, amount));
        Ok(())
    }

    /// Permissionless XLM reward funding: swaps XLM -> TOKEN on `SaturnAMM` with `recipient = self`
    /// and invokes `sync_pool()` WITHOUT manually adding `bought_tokens` to reserves, so the
    /// SEP-41 excess-balance sweep accounts for `bought_tokens + fee_tok` exactly once.
    pub fn fund_rewards_xlm(
        env: Env,
        from: Address,
        xlm_amount: i128,
        min_tokens_out: i128,
    ) -> Result<i128, StakingError> {
        from.require_auth();
        bump_instance(&env);
        if xlm_amount <= 0 {
            return Err(StakingError::InvalidAmount);
        }
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);

        // 1. Sync & persist state BEFORE external call to SaturnAMM
        Self::sync_inner(&env, &cfg, &mut g, &mut ring);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);

        // 2. Transfer XLM from caller directly into SaturnAMM and execute pre_funded swap
        let self_addr = env.current_contract_address();
        token::Client::new(&env, &cfg.xlm_token).transfer(&from, &cfg.saturn_amm, &xlm_amount);

        let swap_args: Vec<Val> = vec![
            &env,
            self_addr.clone().into_val(&env),
            cfg.token.clone().into_val(&env),
            true.into_val(&env), // xlm_to_token
            xlm_amount.into_val(&env),
            min_tokens_out.into_val(&env),
            self_addr.into_val(&env), // recipient = StakingPool
            true.into_val(&env),      // pre_funded = true
        ];
        let bought_tokens: i128 =
            env.invoke_contract(&cfg.saturn_amm, &Symbol::new(&env, "swap"), swap_args);

        // 3. Reload & sweep excess ONCE (captures `bought_tokens + 12.5% staking_fee_tok` with zero double-count!)
        let mut g2 = Self::load_global(&env);
        let mut ring2 = Self::load_ring(&env);
        Self::sync_inner(&env, &cfg, &mut g2, &mut ring2);
        env.storage().instance().set(&DataKey::Global, &g2);
        env.storage().instance().set(&DataKey::RingBuffer, &ring2);

        env.events().publish(
            (symbol_short!("stake"), symbol_short!("fund_x")),
            (from, xlm_amount, bought_tokens),
        );
        Ok(bought_tokens)
    }

    // ------------------------------------------------------------------------
    // Stake, Claim, LIFO Power Down & Withdraw
    // ------------------------------------------------------------------------

    /// Stakes `amount` tokens. Strictly enforces the pre-transfer `sync_pool()` invariant
    /// so user principal can NEVER be swept as reward revenue.
    pub fn stake(env: Env, user: Address, amount: i128) -> Result<(), StakingError> {
        user.require_auth();
        bump_instance(&env);
        if amount <= 0 {
            return Err(StakingError::InvalidAmount);
        }
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);

        // 1. PRE-TRANSFER sync_pool() (CRITICAL invariant: sweeps pending rewards BEFORE pulling principal!)
        Self::sync_inner(&env, &cfg, &mut g, &mut ring);

        // 2. Load & settle user's existing position
        let mut u = Self::load_user(&env, &user, &g);
        Self::settle_user(&env, &mut g, &mut u);

        // 3. Transfer staked principal and immediately update `total_staked_principal`
        token::Client::new(&env, &cfg.token).transfer(&user, &env.current_contract_address(), &amount);
        g.total_staked_principal += amount;

        // 4. Compact into 14-day UTC epoch StakeLot (guaranteed <= 53 lots)
        let now = env.ledger().timestamp();
        let cur_epoch = now / EPOCH_SECS;

        let merged_last = if !u.lots.is_empty() {
            let last_idx = u.lots.len() - 1;
            let last = u.lots.get(last_idx).unwrap();
            if last.epoch == cur_epoch {
                // Remove old lot contribution from global alpha/beta & ring buffer
                let old_rel = last.staked_at.saturating_sub(g.pool_start_ts);
                let (old_a, old_b) = lot_affine_params(last.amount, old_rel);
                let old_mat = lot_maturity_epoch(last.staked_at);
                g.total_alpha -= old_a;
                g.total_beta -= old_b;
                Self::ring_sub(&mut ring, old_mat, old_a, old_b, last.amount);

                // Volume-weighted timestamp merge
                let new_amt = last.amount + amount;
                let weighted_ts_num = (last.amount as u128) * (last.staked_at as u128)
                    + (amount as u128) * (now as u128);
                let new_ts = (weighted_ts_num / (new_amt as u128)) as u64;

                let new_lot = StakeLot {
                    epoch: cur_epoch,
                    amount: new_amt,
                    staked_at: new_ts,
                };
                u.lots.set(last_idx, new_lot);

                let new_rel = new_ts.saturating_sub(g.pool_start_ts);
                let (new_a, new_b) = lot_affine_params(new_amt, new_rel);
                let new_mat = lot_maturity_epoch(new_ts);
                g.total_alpha += new_a;
                g.total_beta += new_b;
                Self::ring_add(&mut ring, new_mat, new_a, new_b, new_amt);
                true
            } else {
                false
            }
        } else {
            false
        };

        if !merged_last {
            let new_lot = StakeLot {
                epoch: cur_epoch,
                amount,
                staked_at: now,
            };
            u.lots.push_back(new_lot);
            assert!(u.lots.len() <= MAX_LOTS, "StakeLot bound invariant");

            let rel = now.saturating_sub(g.pool_start_ts);
            let (a, b) = lot_affine_params(amount, rel);
            let mat = lot_maturity_epoch(now);
            g.total_alpha += a;
            g.total_beta += b;
            Self::ring_add(&mut ring, mat, a, b, amount);
        }

        // Refresh active AMM fee vote weight if user previously voted
        Self::refresh_user_fee_vote(&mut g, &mut u, now);

        Self::save_user(&env, &user, &u);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);

        // Piggyback post-graduation TWAP buyback drip (acyclic, non-reverting)
        Self::piggyback_post_grad_buyback(&env, &cfg);

        env.events()
            .publish((symbol_short!("stake"), symbol_short!("deposit")), (user, amount));
        Ok(())
    }

    /// Claims accrued staking rewards in O(1) via Dual-Accumulator settlement.
    pub fn claim_rewards(env: Env, user: Address) -> Result<i128, StakingError> {
        user.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);

        Self::sync_inner(&env, &cfg, &mut g, &mut ring);
        let mut u = Self::load_user(&env, &user, &g);
        Self::settle_user(&env, &mut g, &mut u);

        let payout = u.pending_rewards.min(g.unclaimed_rewards);
        if payout <= 0 {
            return Err(StakingError::NothingToClaim);
        }
        u.pending_rewards -= payout;
        g.unclaimed_rewards -= payout;

        Self::refresh_user_fee_vote(&mut g, &mut u, env.ledger().timestamp());
        Self::save_user(&env, &user, &u);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);

        token::Client::new(&env, &cfg.token).transfer(&env.current_contract_address(), &user, &payout);

        Self::piggyback_post_grad_buyback(&env, &cfg);

        env.events()
            .publish((symbol_short!("stake"), symbol_short!("claim")), (user, payout));
        Ok(payout)
    }

    /// Initiates a 3-Day (`72h`) LIFO (`Newest-Lots-First`) Power Down.
    /// Touches `3.0x` `matured_amount` strictly LAST with exact integer subtraction (zero drift).
    pub fn power_down(env: Env, user: Address, unstake_amount: i128) -> Result<u64, StakingError> {
        user.require_auth();
        bump_instance(&env);
        if unstake_amount <= 0 {
            return Err(StakingError::InvalidAmount);
        }
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);

        Self::sync_inner(&env, &cfg, &mut g, &mut ring);
        let mut u = Self::load_user(&env, &user, &g);
        Self::settle_user(&env, &mut g, &mut u);

        let now = env.ledger().timestamp();
        if now < u.locked_until_proposal_end {
            return Err(StakingError::DaoVoteLocked);
        }
        if u.pending_power_downs.len() >= MAX_PENDING_POWER_DOWNS {
            return Err(StakingError::MaxPendingPowerDowns);
        }

        // Verify total staked balance >= unstake_amount
        let mut total_user_staked = u.matured_amount;
        for i in 0..u.lots.len() {
            total_user_staked += u.lots.get(i).unwrap().amount;
        }
        if total_user_staked < unstake_amount {
            return Err(StakingError::InsufficientStakedBalance);
        }

        // LIFO pop from newest lots first
        let mut remaining = unstake_amount;
        while remaining > 0 && !u.lots.is_empty() {
            let last_idx = u.lots.len() - 1;
            let mut lot = u.lots.get(last_idx).unwrap();
            let take = remaining.min(lot.amount);

            let rel = lot.staked_at.saturating_sub(g.pool_start_ts);
            let (rem_a, rem_b) = lot_affine_params(take, rel);
            let mat = lot_maturity_epoch(lot.staked_at);
            g.total_alpha -= rem_a;
            g.total_beta -= rem_b;
            Self::ring_sub(&mut ring, mat, rem_a, rem_b, take);

            if take == lot.amount {
                u.lots.pop_back();
            } else {
                lot.amount -= take;
                u.lots.set(last_idx, lot);
            }
            remaining -= take;
        }

        // Touch 3.0x matured_amount strictly LAST
        if remaining > 0 {
            u.matured_amount -= remaining;
            g.total_matured_sp -= 3 * remaining;
        }

        g.total_staked_principal -= unstake_amount;
        g.total_pending_power_downs += unstake_amount;

        let unlock_at = now.saturating_add(POWER_DOWN_SECS);
        u.pending_power_downs.push_back(PowerDown {
            amount: unstake_amount,
            unlock_at,
        });

        Self::refresh_user_fee_vote(&mut g, &mut u, now);
        Self::save_user(&env, &user, &u);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);

        env.events().publish(
            (symbol_short!("stake"), symbol_short!("pwrdwn")),
            (user, unstake_amount, unlock_at),
        );
        Ok(unlock_at)
    }

    /// Withdraws all unlocked (`now >= unlock_at`) 3-day Power Down entries.
    pub fn withdraw_power_down(env: Env, user: Address) -> Result<i128, StakingError> {
        user.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);

        Self::sync_inner(&env, &cfg, &mut g, &mut ring);
        let mut u = Self::load_user(&env, &user, &g);

        let now = env.ledger().timestamp();
        let mut withdrawn = 0i128;
        let mut kept = Vec::new(&env);
        for i in 0..u.pending_power_downs.len() {
            let pd = u.pending_power_downs.get(i).unwrap();
            if now >= pd.unlock_at {
                withdrawn += pd.amount;
            } else {
                kept.push_back(pd);
            }
        }
        if withdrawn <= 0 {
            return Err(StakingError::NothingToWithdraw);
        }

        u.pending_power_downs = kept;
        g.total_pending_power_downs -= withdrawn;

        Self::save_user(&env, &user, &u);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);

        token::Client::new(&env, &cfg.token).transfer(
            &env.current_contract_address(),
            &user,
            &withdrawn,
        );

        env.events().publish(
            (symbol_short!("stake"), symbol_short!("wdrw")),
            (user, withdrawn),
        );
        Ok(withdrawn)
    }

    // ------------------------------------------------------------------------
    // AMM Dynamic Fee Voting & SaturnDAO Vote Lock Hooks
    // ------------------------------------------------------------------------

    /// Casts or updates a staker's preferred AMM fee in `30..=100` bps using `>= 72h` warmed `SP`.
    pub fn vote_amm_fee(env: Env, user: Address, fee_bps: u32) -> Result<(), StakingError> {
        user.require_auth();
        bump_instance(&env);
        if !(MIN_AMM_LAUNCHPAD_FEE_BPS..=MAX_AMM_FEE_BPS).contains(&fee_bps) {
            return Err(StakingError::InvalidFeeVote);
        }
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return Err(StakingError::NotInitialized);
        }
        let mut ring = Self::load_ring(&env);
        Self::sync_inner(&env, &cfg, &mut g, &mut ring);

        let mut u = Self::load_user(&env, &user, &g);
        Self::settle_user(&env, &mut g, &mut u);

        let now = env.ledger().timestamp();
        let wsp = Self::compute_warmed_sp(&u, now);
        if wsp <= 0 {
            return Err(StakingError::NoWarmedStakePower);
        }

        // Remove previous vote weight
        if u.voted_fee_bps > 0 && u.voted_sp_weight > 0 {
            g.fee_vote_numerator -= (u.voted_fee_bps as i128) * u.voted_sp_weight;
            g.fee_vote_denominator -= u.voted_sp_weight;
        }
        u.voted_fee_bps = fee_bps;
        u.voted_sp_weight = wsp;
        g.fee_vote_numerator += (fee_bps as i128) * wsp;
        g.fee_vote_denominator += wsp;

        Self::save_user(&env, &user, &u);
        env.storage().instance().set(&DataKey::Global, &g);
        env.storage().instance().set(&DataKey::RingBuffer, &ring);

        env.events().publish(
            (symbol_short!("stake"), symbol_short!("feevote")),
            (user, fee_bps, wsp),
        );
        Ok(())
    }

    /// Called by `SaturnDAO` when `user` votes on a proposal to lock `power_down()` until `proposal_end_ts`.
    pub fn lock_for_dao_vote(
        env: Env,
        user: Address,
        proposal_end_ts: u64,
    ) -> Result<(), StakingError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env);
        let dao = cfg.saturn_dao.ok_or(StakingError::Unauthorized)?;
        dao.require_auth();

        let g = Self::load_global(&env);
        let mut u = Self::load_user(&env, &user, &g);
        if proposal_end_ts > u.locked_until_proposal_end {
            u.locked_until_proposal_end = proposal_end_ts;
            Self::save_user(&env, &user, &u);
        }
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Read-Only Queries
    // ------------------------------------------------------------------------

    pub fn get_voted_fee_bps(env: Env) -> u32 {
        let g = Self::load_global(&env);
        if g.fee_vote_denominator <= 0 {
            return DEFAULT_AMM_LAUNCHPAD_FEE_BPS;
        }
        let avg = (g.fee_vote_numerator / g.fee_vote_denominator) as u32;
        avg.clamp(MIN_AMM_LAUNCHPAD_FEE_BPS, MAX_AMM_FEE_BPS)
    }

    /// Returns current total Stake Power (`SP`) for `user` (including Day-0 lots).
    pub fn user_sp(env: Env, user: Address) -> i128 {
        let g = Self::load_global(&env);
        let u = Self::load_user(&env, &user, &g);
        let now = env.ledger().timestamp();
        let mut sp = 3 * u.matured_amount;
        for i in 0..u.lots.len() {
            let lot = u.lots.get(i).unwrap();
            sp += lot_sp_at(lot.amount, lot.staked_at, now);
        }
        sp
    }

    /// Returns utility-warmed Stake Power (`SP`) counting ONLY lots aged `>= 72 hours` (`259,200s`).
    pub fn warmed_sp(env: Env, user: Address) -> i128 {
        let g = Self::load_global(&env);
        let u = Self::load_user(&env, &user, &g);
        Self::compute_warmed_sp(&u, env.ledger().timestamp())
    }

    /// Returns DAO-eligible `SP` for a proposal created at `proposal_created_at`:
    /// counts `matured_amount` plus lots with `staked_at < proposal_created_at` AND `age >= 72h`.
    pub fn eligible_dao_sp(env: Env, user: Address, proposal_created_at: u64) -> i128 {
        let g = Self::load_global(&env);
        let u = Self::load_user(&env, &user, &g);
        let now = env.ledger().timestamp();
        let mut sp = 3 * u.matured_amount;
        for i in 0..u.lots.len() {
            let lot = u.lots.get(i).unwrap();
            if lot.staked_at < proposal_created_at
                && now >= lot.staked_at.saturating_add(WARMUP_SECS)
            {
                sp += lot_sp_at(lot.amount, lot.staked_at, now);
            }
        }
        sp
    }

    /// Returns current global total Stake Power (`SP`).
    pub fn total_sp(env: Env) -> i128 {
        let g = Self::load_global(&env);
        if !g.initialized {
            return 0;
        }
        let now = env.ledger().timestamp();
        let t_rel = now.saturating_sub(g.pool_start_ts);
        g.total_matured_sp + eval_affine_sp(g.total_alpha, g.total_beta, t_rel)
    }

    pub fn get_global_state(env: Env) -> GlobalState {
        bump_instance(&env);
        Self::load_global(&env)
    }

    pub fn get_user_stake(env: Env, user: Address) -> UserStake {
        let g = Self::load_global(&env);
        Self::load_user(&env, &user, &g)
    }

    /// Estimates pending claimable rewards for `user` at current ledger timestamp (read-only).
    pub fn preview_rewards(env: Env, user: Address) -> i128 {
        let cfg = Self::load_config(&env);
        let mut g = Self::load_global(&env);
        if !g.initialized {
            return 0;
        }
        let mut ring = Self::load_ring(&env);
        Self::sync_inner_readonly(&env, &cfg, &mut g, &mut ring);
        let mut u = Self::load_user(&env, &user, &g);
        Self::settle_user(&env, &mut g, &mut u);
        u.pending_rewards.min(g.unclaimed_rewards)
    }

    // ------------------------------------------------------------------------
    // Internal Accounting Engine
    // ------------------------------------------------------------------------

    fn load_config(env: &Env) -> PoolConfig {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .expect("not initialized")
    }

    fn load_global(env: &Env) -> GlobalState {
        env.storage()
            .instance()
            .get(&DataKey::Global)
            .expect("not initialized")
    }

    fn load_ring(env: &Env) -> Vec<MaturingEntry> {
        env.storage()
            .instance()
            .get(&DataKey::RingBuffer)
            .unwrap_or_else(|| empty_ring(env))
    }

    fn load_user(env: &Env, user: &Address, g: &GlobalState) -> UserStake {
        let key = DataKey::User(user.clone());
        match env.storage().persistent().get::<DataKey, UserStake>(&key) {
            Some(u) => {
                bump_persistent(env, &key);
                u
            }
            None => UserStake {
                matured_amount: 0,
                lots: Vec::new(env),
                last_i0: g.acc_i0,
                last_i1: g.acc_i1,
                pending_rewards: 0,
                pending_power_downs: Vec::new(env),
                voted_fee_bps: 0,
                voted_sp_weight: 0,
                locked_until_proposal_end: 0,
            },
        }
    }

    fn save_user(env: &Env, user: &Address, u: &UserStake) {
        let key = DataKey::User(user.clone());
        env.storage().persistent().set(&key, u);
        bump_persistent(env, &key);
    }

    fn ring_add(ring: &mut Vec<MaturingEntry>, mat_epoch: u64, alpha: i128, beta: i128, amount: i128) {
        let slot = (mat_epoch % (MAX_LOTS as u64)) as u32;
        let mut entry = ring.get(slot).unwrap();
        if entry.amount == 0 {
            entry.mat_epoch = mat_epoch;
        }
        entry.alpha += alpha;
        entry.beta += beta;
        entry.amount += amount;
        ring.set(slot, entry);
    }

    fn ring_sub(ring: &mut Vec<MaturingEntry>, mat_epoch: u64, alpha: i128, beta: i128, amount: i128) {
        let slot = (mat_epoch % (MAX_LOTS as u64)) as u32;
        let mut entry = ring.get(slot).unwrap();
        if entry.mat_epoch == mat_epoch && entry.amount >= amount {
            entry.alpha -= alpha;
            entry.beta -= beta;
            entry.amount -= amount;
            if entry.amount == 0 {
                entry.mat_epoch = 0;
                entry.alpha = 0;
                entry.beta = 0;
            }
            ring.set(slot, entry);
        }
    }

    fn emit_interval(cfg: &PoolConfig, g: &mut GlobalState, t_start: u64, t_end: u64) {
        if t_end <= t_start {
            return;
        }
        let dt = t_end - t_start;

        // 1. Annual 12%/yr Padé (2,2) decay on `unreleased_reserve`
        let (new_unrel, rel_annual) = decay_annual_12pct(g.unreleased_reserve, dt);
        g.unreleased_reserve = new_unrel;

        // 2. Fast exponential 3.33%/day (10^12-scaled) Padé (2,2) decay on `active_fast_reserve_12`
        let (new_fast_12, rel_fast_12) = decay_fast_stream_12(g.active_fast_reserve_12, dt);
        g.active_fast_reserve_12 = new_fast_12;
        g.fast_emitted_carry_12 += rel_fast_12;
        let rel_fast_tok = (g.fast_emitted_carry_12 / SCALE_12).min(g.fast_reserve_backing);
        g.fast_emitted_carry_12 -= rel_fast_tok * SCALE_12;
        g.fast_reserve_backing -= rel_fast_tok;

        let total_released = rel_annual + rel_fast_tok;
        if total_released <= 0 {
            return;
        }

        // 3. Evaluate midpoint total SP & apply MIN_EFFECTIVE_SP floor
        let t_mid_abs = t_start + (dt / 2);
        let t_mid_rel = t_mid_abs.saturating_sub(g.pool_start_ts);
        let active_sp = eval_affine_sp(g.total_alpha, g.total_beta, t_mid_rel);
        let total_sp_mid = g.total_matured_sp + active_sp;

        if total_sp_mid <= 0 {
            // Zero active stakers -> 100% stays in unreleased_reserve (zero division impossible!)
            g.unreleased_reserve += total_released;
            return;
        }

        let effective_sp = total_sp_mid.max(cfg.min_effective_sp);
        let allocated = if total_sp_mid < cfg.min_effective_sp {
            let alloc = mul_div_floor(total_released, total_sp_mid, cfg.min_effective_sp);
            let unallocated = total_released - alloc;
            g.unreleased_reserve += unallocated;
            alloc
        } else {
            total_released
        };

        if allocated <= 0 {
            return;
        }

        // 4. Advance Dual-Accumulators (I_0, I_1) using effective_sp:
        // Note: `di0 = total_released * 10^18 / effective_sp` distributes `total_sp_mid / effective_sp * total_released == allocated`!
        let di0 = mul_div_floor(total_released, SCALE_18, effective_sp);
        let di1 = mul_div_floor(
            mul_div_floor(total_released, SCALE_18, effective_sp),
            t_mid_rel as i128,
            1,
        );
        g.acc_i0 += di0;
        g.acc_i1 += di1;
        g.unclaimed_rewards += allocated;
    }

    fn sync_inner(
        env: &Env,
        cfg: &PoolConfig,
        g: &mut GlobalState,
        ring: &mut Vec<MaturingEntry>,
    ) {
        let now = env.ledger().timestamp();
        let cur_epoch = now / EPOCH_SECS;

        // Process at most 53 epoch maturity boundaries (any further epochs have empty slots!)
        let max_ring_epoch = g.last_processed_epoch.saturating_add(MAX_LOTS as u64);
        let step_end_epoch = cur_epoch.min(max_ring_epoch);

        let mut e = g.last_processed_epoch.saturating_add(1);
        while e <= step_end_epoch {
            let boundary_ts = e.saturating_mul(EPOCH_SECS);
            if boundary_ts > g.last_sync_ts {
                Self::emit_interval(cfg, g, g.last_sync_ts, boundary_ts);
                g.last_sync_ts = boundary_ts;
            }
            let slot = (e % (MAX_LOTS as u64)) as u32;
            let entry = ring.get(slot).unwrap();
            if entry.amount > 0 && entry.mat_epoch == e {
                // Save exact accumulator snapshot at maturity boundary for passive users
                let skey = DataKey::EpochSnapshot(e);
                env.storage().persistent().set(
                    &skey,
                    &AccSnapshot {
                        i0: g.acc_i0,
                        i1: g.acc_i1,
                    },
                );
                bump_persistent(env, &skey);

                g.total_alpha -= entry.alpha;
                g.total_beta -= entry.beta;
                g.total_matured_sp += 3 * entry.amount;
                ring.set(
                    slot,
                    MaturingEntry {
                        mat_epoch: 0,
                        alpha: 0,
                        beta: 0,
                        amount: 0,
                    },
                );
            }
            g.last_processed_epoch = e;
            e += 1;
        }

        if cur_epoch > g.last_processed_epoch {
            g.last_processed_epoch = cur_epoch;
        }

        if now > g.last_sync_ts {
            Self::emit_interval(cfg, g, g.last_sync_ts, now);
            g.last_sync_ts = now;
        }

        // Sweep any excess SEP-41 balance (from AMM 12.5% fee, FeeRouter, or direct transfers)
        Self::sweep_excess(env, cfg, g);
    }

    fn sync_inner_readonly(
        env: &Env,
        cfg: &PoolConfig,
        g: &mut GlobalState,
        ring: &mut Vec<MaturingEntry>,
    ) {
        let now = env.ledger().timestamp();
        let cur_epoch = now / EPOCH_SECS;
        let max_ring_epoch = g.last_processed_epoch.saturating_add(MAX_LOTS as u64);
        let step_end_epoch = cur_epoch.min(max_ring_epoch);

        let mut e = g.last_processed_epoch.saturating_add(1);
        while e <= step_end_epoch {
            let boundary_ts = e.saturating_mul(EPOCH_SECS);
            if boundary_ts > g.last_sync_ts {
                Self::emit_interval(cfg, g, g.last_sync_ts, boundary_ts);
                g.last_sync_ts = boundary_ts;
            }
            let slot = (e % (MAX_LOTS as u64)) as u32;
            let entry = ring.get(slot).unwrap();
            if entry.amount > 0 && entry.mat_epoch == e {
                g.total_alpha -= entry.alpha;
                g.total_beta -= entry.beta;
                g.total_matured_sp += 3 * entry.amount;
                ring.set(
                    slot,
                    MaturingEntry {
                        mat_epoch: 0,
                        alpha: 0,
                        beta: 0,
                        amount: 0,
                    },
                );
            }
            g.last_processed_epoch = e;
            e += 1;
        }
        if cur_epoch > g.last_processed_epoch {
            g.last_processed_epoch = cur_epoch;
        }
        if now > g.last_sync_ts {
            Self::emit_interval(cfg, g, g.last_sync_ts, now);
            g.last_sync_ts = now;
        }
    }

    fn sweep_excess(env: &Env, cfg: &PoolConfig, g: &mut GlobalState) {
        let actual_bal =
            token::Client::new(env, &cfg.token).balance(&env.current_contract_address());
        let expected_bal = g.total_staked_principal
            + g.total_pending_power_downs
            + g.unreleased_reserve
            + g.fast_reserve_backing
            + g.unclaimed_rewards;
        if actual_bal > expected_bal {
            let excess = actual_bal - expected_bal;
            let to_fast = excess / 2;
            let to_unrel = excess - to_fast;
            g.fast_reserve_backing += to_fast;
            g.active_fast_reserve_12 += to_fast * SCALE_12;
            g.unreleased_reserve += to_unrel;
        }
    }

    fn settle_user(env: &Env, g: &mut GlobalState, u: &mut UserStake) {
        let di0_total = g.acc_i0 - u.last_i0;
        let di1_total = g.acc_i1 - u.last_i1;

        let mut earned = 0i128;

        // 1. Existing matured tokens earn constant 3.0x SP * di0
        if u.matured_amount > 0 && di0_total > 0 {
            earned += mul_div_floor(3 * u.matured_amount, di0_total, SCALE_18);
        }

        // 2. Active lots: split cleanly at exact maturity epoch if crossed
        let mut active_lots = Vec::new(env);
        for i in 0..u.lots.len() {
            let lot = u.lots.get(i).unwrap();
            let mat_epoch = lot_maturity_epoch(lot.staked_at);
            let rel = lot.staked_at.saturating_sub(g.pool_start_ts);
            let (a_lot, b_lot) = lot_affine_params(lot.amount, rel);

            if mat_epoch <= g.last_processed_epoch {
                let snap: AccSnapshot = env
                    .storage()
                    .persistent()
                    .get(&DataKey::EpochSnapshot(mat_epoch))
                    .unwrap_or(AccSnapshot {
                        i0: g.acc_i0,
                        i1: g.acc_i1,
                    });
                let pre_di0 = (snap.i0 - u.last_i0).max(0);
                let pre_di1 = (snap.i1 - u.last_i1).max(0);
                earned += dual_acc_reward(a_lot, b_lot, pre_di0, pre_di1);

                let post_di0 = (g.acc_i0 - snap.i0).max(0);
                if post_di0 > 0 {
                    earned += mul_div_floor(3 * lot.amount, post_di0, SCALE_18);
                }
                u.matured_amount += lot.amount;
            } else {
                if di0_total > 0 || di1_total > 0 {
                    earned += dual_acc_reward(a_lot, b_lot, di0_total, di1_total);
                }
                active_lots.push_back(lot);
            }
        }

        u.lots = active_lots;
        u.last_i0 = g.acc_i0;
        u.last_i1 = g.acc_i1;
        u.pending_rewards += earned;
    }

    fn compute_warmed_sp(u: &UserStake, now: u64) -> i128 {
        let mut sp = 3 * u.matured_amount;
        for i in 0..u.lots.len() {
            let lot = u.lots.get(i).unwrap();
            if now >= lot.staked_at.saturating_add(WARMUP_SECS) {
                sp += lot_sp_at(lot.amount, lot.staked_at, now);
            }
        }
        sp
    }

    fn refresh_user_fee_vote(g: &mut GlobalState, u: &mut UserStake, now: u64) {
        if u.voted_fee_bps == 0 {
            return;
        }
        let new_wsp = Self::compute_warmed_sp(u, now);
        if u.voted_sp_weight > 0 {
            g.fee_vote_numerator -= (u.voted_fee_bps as i128) * u.voted_sp_weight;
            g.fee_vote_denominator -= u.voted_sp_weight;
        }
        u.voted_sp_weight = new_wsp;
        if new_wsp > 0 {
            g.fee_vote_numerator += (u.voted_fee_bps as i128) * new_wsp;
            g.fee_vote_denominator += new_wsp;
        } else {
            u.voted_fee_bps = 0;
        }
    }

    fn piggyback_post_grad_buyback(env: &Env, cfg: &PoolConfig) {
        let args: Vec<Val> = vec![env, cfg.token.clone().into_val(env)];
        let _: i128 = env.invoke_contract(
            &cfg.launchpad_factory,
            &Symbol::new(env, "piggyback_post_grad_buyback"),
            args,
        );
    }
}
