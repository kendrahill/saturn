#![no_std]

//! SaturnAMM — Dynamic & Fixed Constant-Product DEX (`FEE_DENOM = 10_000_000`).
//!
//! Audit-Hardened Architecture:
//! - Pools stored in individual `Persistent` `DataKey::Pool(token)` entries.
//! - Exact two-sided swap math using `FEE_DENOM = 10_000_000` (`x1 * y1 > x0 * y0` strictly).
//! - Acyclic call graph:
//!   - Pushes `12.5%` TOKEN fees to `StakingPool` via plain SEP-41 `TOKEN.transfer` (never invokes `StakingPool`).
//!   - Accrues `12.5%` Creator XLM into pull-based `claimable_xlm[creator]`.
//!   - Skips holder discount lookups when `caller` is `StakingPool`, `FeeRouter`, or `LaunchpadFactory`.
//!   - Always calls `FeeRouter.route_xlm(amount, allow_auto_flush = false)`, and defers routing into
//!     `pending_router_xlm` when `caller == FeeRouter` so `FeeRouter.flush_buyback()` NEVER re-enters `FeeRouter`.
//! - `16`-slot circular `Observation` TWAP ring-buffer (`120s` spacing, `32m` horizon,
//!   updated strictly BEFORE reserve mutation, with `max(grad_price, current_twap)` 30m post-grad guard).

use saturn_math::{
    amm_launchpad_buy, amm_launchpad_sell, amm_standard_swap, isqrt, mul_div_floor,
    DEFAULT_AMM_LAUNCHPAD_FEE_BPS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD,
    MAX_AMM_FEE_BPS, MIN_AMM_LAUNCHPAD_FEE_BPS, PERSISTENT_BUMP_AMOUNT,
    PERSISTENT_LIFETIME_THRESHOLD, SCALE_18, STD_AMM_FEE_BPS, TWAP_MIN_SPACING_SECS, TWAP_SLOTS,
    TWAP_WINDOW_SECS,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, BytesN,
    Env, IntoVal, Symbol, Val, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum AmmError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    PoolAlreadyExists = 4,
    PoolNotFound = 5,
    InvalidAmount = 6,
    SlippageExceeded = 7,
    InsufficientLp = 8,
    NothingToClaim = 9,
    InvalidPreFundedCaller = 10,
    InsufficientPreFundedBalance = 11,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AmmConfig {
    pub governance: Address,
    pub xlm_token: Address,
    pub fee_router: Address,
    pub black_hole: Address,
    pub launchpad_factory: Address,
    pub strn_staking_pool: Option<Address>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PoolInfo {
    pub token: Address,
    pub is_launchpad: bool,
    pub creator: Address,
    pub staking_pool: Option<Address>,
    pub reserve_xlm: i128,
    pub reserve_tok: i128,
    pub total_lp: i128,
    pub fee_bps: u32,
    pub last_fee_sync_ts: u64,
    pub graduation_ts: u64,
    pub graduation_price_18: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Observation {
    pub ts: u64,
    pub cum_price: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TwapState {
    pub obs: Vec<Observation>,
    pub head: u32,
    pub count: u32,
    pub last_ts: u64,
    pub last_cum_price: i128,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    PendingRouterXlm,
    Pool(Address),
    Twap(Address),
    LpBalance(Address, Address), // (pool_token, owner)
    ClaimableXlm(Address),       // creator
}

const FEE_SYNC_INTERVAL_SECS: u64 = 3_600; // 1 hour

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

fn spot_price_18(reserve_xlm: i128, reserve_tok: i128) -> i128 {
    if reserve_xlm <= 0 || reserve_tok <= 0 {
        return 0;
    }
    mul_div_floor(reserve_xlm, SCALE_18, reserve_tok)
}

#[contract]
pub struct SaturnAMM;

#[contractimpl]
impl SaturnAMM {
    pub fn initialize(
        env: Env,
        governance: Address,
        xlm_token: Address,
        fee_router: Address,
        black_hole: Address,
        launchpad_factory: Address,
    ) -> Result<(), AmmError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(AmmError::AlreadyInitialized);
        }
        let cfg = AmmConfig {
            governance,
            xlm_token,
            fee_router,
            black_hole,
            launchpad_factory,
            strn_staking_pool: None,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        env.storage()
            .instance()
            .set(&DataKey::PendingRouterXlm, &0i128);
        bump_instance(&env);
        Ok(())
    }

    pub fn set_strn_staking_pool(
        env: Env,
        caller: Address,
        strn_staking_pool: Address,
    ) -> Result<(), AmmError> {
        caller.require_auth();
        bump_instance(&env);
        let mut cfg = Self::load_config(&env)?;
        if caller != cfg.governance && caller != cfg.launchpad_factory {
            return Err(AmmError::Unauthorized);
        }
        cfg.strn_staking_pool = Some(strn_staking_pool);
        env.storage().instance().set(&DataKey::Config, &cfg);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), AmmError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    /// Creates a graduated Launchpad pool (`XLM / token`), minting initial LP to `lp_recipient`
    /// (typically `TokenLocker` directly or `LaunchpadFactory` to lock in `TokenLocker`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_launchpad_pool(
        env: Env,
        token_addr: Address,
        creator: Address,
        staking_pool: Address,
        xlm_amount: i128,
        tok_amount: i128,
        lp_recipient: Address,
    ) -> Result<i128, AmmError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.launchpad_factory.require_auth();

        if xlm_amount <= 0 || tok_amount <= 0 {
            return Err(AmmError::InvalidAmount);
        }
        let pkey = DataKey::Pool(token_addr.clone());
        if env.storage().persistent().has(&pkey) {
            return Err(AmmError::PoolAlreadyExists);
        }

        // Expect LaunchpadFactory to have transferred initial reserves OR pull from factory
        let self_addr = env.current_contract_address();
        let xlm = token::Client::new(&env, &cfg.xlm_token);
        let tok = token::Client::new(&env, &token_addr);
        if tok.balance(&self_addr) < tok_amount {
            tok.transfer(&cfg.launchpad_factory, &self_addr, &tok_amount);
        }
        if xlm.balance(&self_addr) < xlm_amount {
            xlm.transfer(&cfg.launchpad_factory, &self_addr, &xlm_amount);
        }

        let initial_lp = isqrt(xlm_amount * tok_amount);
        if initial_lp <= 0 {
            return Err(AmmError::InvalidAmount);
        }

        let now = env.ledger().timestamp();
        let grad_price = spot_price_18(xlm_amount, tok_amount);

        let pool = PoolInfo {
            token: token_addr.clone(),
            is_launchpad: true,
            creator: creator.clone(),
            staking_pool: Some(staking_pool),
            reserve_xlm: xlm_amount,
            reserve_tok: tok_amount,
            total_lp: initial_lp,
            fee_bps: DEFAULT_AMM_LAUNCHPAD_FEE_BPS,
            last_fee_sync_ts: now,
            graduation_ts: now,
            graduation_price_18: grad_price,
        };
        env.storage().persistent().set(&pkey, &pool);
        bump_persistent(&env, &pkey);

        Self::init_twap(&env, &token_addr, now);
        Self::credit_lp(&env, &token_addr, &lp_recipient, initial_lp);

        env.events().publish(
            (symbol_short!("amm"), symbol_short!("new_lp")),
            (token_addr, xlm_amount, tok_amount, initial_lp),
        );
        Ok(initial_lp)
    }

    /// Creates a standard non-launchpad pool (`0.30%` fixed fee: `25 bps` LP + `5 bps` FeeRouter).
    pub fn create_standard_pool(
        env: Env,
        provider: Address,
        token_addr: Address,
        xlm_amount: i128,
        tok_amount: i128,
    ) -> Result<i128, AmmError> {
        provider.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        if xlm_amount <= 0 || tok_amount <= 0 {
            return Err(AmmError::InvalidAmount);
        }
        let pkey = DataKey::Pool(token_addr.clone());
        if env.storage().persistent().has(&pkey) {
            return Err(AmmError::PoolAlreadyExists);
        }

        let self_addr = env.current_contract_address();
        token::Client::new(&env, &cfg.xlm_token).transfer(&provider, &self_addr, &xlm_amount);
        token::Client::new(&env, &token_addr).transfer(&provider, &self_addr, &tok_amount);

        let initial_lp = isqrt(xlm_amount * tok_amount);
        if initial_lp <= 0 {
            return Err(AmmError::InvalidAmount);
        }

        let now = env.ledger().timestamp();
        let pool = PoolInfo {
            token: token_addr.clone(),
            is_launchpad: false,
            creator: provider.clone(),
            staking_pool: None,
            reserve_xlm: xlm_amount,
            reserve_tok: tok_amount,
            total_lp: initial_lp,
            fee_bps: STD_AMM_FEE_BPS,
            last_fee_sync_ts: now,
            graduation_ts: now,
            graduation_price_18: spot_price_18(xlm_amount, tok_amount),
        };
        env.storage().persistent().set(&pkey, &pool);
        bump_persistent(&env, &pkey);

        Self::init_twap(&env, &token_addr, now);
        Self::credit_lp(&env, &token_addr, &provider, initial_lp);

        env.events().publish(
            (symbol_short!("amm"), symbol_short!("new_std")),
            (token_addr, xlm_amount, tok_amount, initial_lp),
        );
        Ok(initial_lp)
    }

    /// Adds balanced liquidity to an existing pool (updates TWAP strictly before reserve mutation).
    pub fn add_liquidity(
        env: Env,
        provider: Address,
        token_addr: Address,
        xlm_amount: i128,
        tok_amount: i128,
        min_lp: i128,
    ) -> Result<i128, AmmError> {
        provider.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        if xlm_amount <= 0 || tok_amount <= 0 {
            return Err(AmmError::InvalidAmount);
        }

        let pkey = DataKey::Pool(token_addr.clone());
        let mut pool: PoolInfo = env
            .storage()
            .persistent()
            .get(&pkey)
            .ok_or(AmmError::PoolNotFound)?;

        // Update TWAP strictly BEFORE mutating reserves
        Self::update_twap_pre_mutation(&env, &token_addr, pool.reserve_xlm, pool.reserve_tok);

        let lp_from_xlm = mul_div_floor(xlm_amount, pool.total_lp, pool.reserve_xlm);
        let lp_from_tok = mul_div_floor(tok_amount, pool.total_lp, pool.reserve_tok);
        let lp_minted = lp_from_xlm.min(lp_from_tok);
        if lp_minted <= 0 || lp_minted < min_lp {
            return Err(AmmError::SlippageExceeded);
        }

        let xlm_used = mul_div_floor(lp_minted, pool.reserve_xlm, pool.total_lp).max(1);
        let tok_used = mul_div_floor(lp_minted, pool.reserve_tok, pool.total_lp).max(1);

        let self_addr = env.current_contract_address();
        token::Client::new(&env, &cfg.xlm_token).transfer(&provider, &self_addr, &xlm_used);
        token::Client::new(&env, &token_addr).transfer(&provider, &self_addr, &tok_used);

        pool.reserve_xlm += xlm_used;
        pool.reserve_tok += tok_used;
        pool.total_lp += lp_minted;
        env.storage().persistent().set(&pkey, &pool);
        bump_persistent(&env, &pkey);

        Self::credit_lp(&env, &token_addr, &provider, lp_minted);
        Ok(lp_minted)
    }

    /// Removes liquidity (updates TWAP strictly before reserve mutation).
    pub fn remove_liquidity(
        env: Env,
        provider: Address,
        token_addr: Address,
        lp_amount: i128,
        min_xlm: i128,
        min_tok: i128,
    ) -> Result<(i128, i128), AmmError> {
        provider.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        if lp_amount <= 0 {
            return Err(AmmError::InvalidAmount);
        }

        let pkey = DataKey::Pool(token_addr.clone());
        let mut pool: PoolInfo = env
            .storage()
            .persistent()
            .get(&pkey)
            .ok_or(AmmError::PoolNotFound)?;

        let lp_key = DataKey::LpBalance(token_addr.clone(), provider.clone());
        let user_lp: i128 = env.storage().persistent().get(&lp_key).unwrap_or(0);
        if user_lp < lp_amount {
            return Err(AmmError::InsufficientLp);
        }

        Self::update_twap_pre_mutation(&env, &token_addr, pool.reserve_xlm, pool.reserve_tok);

        let xlm_out = mul_div_floor(lp_amount, pool.reserve_xlm, pool.total_lp);
        let tok_out = mul_div_floor(lp_amount, pool.reserve_tok, pool.total_lp);
        if xlm_out < min_xlm || tok_out < min_tok {
            return Err(AmmError::SlippageExceeded);
        }

        env.storage()
            .persistent()
            .set(&lp_key, &(user_lp - lp_amount));
        bump_persistent(&env, &lp_key);

        pool.reserve_xlm -= xlm_out;
        pool.reserve_tok -= tok_out;
        pool.total_lp -= lp_amount;
        env.storage().persistent().set(&pkey, &pool);
        bump_persistent(&env, &pkey);

        let self_addr = env.current_contract_address();
        token::Client::new(&env, &cfg.xlm_token).transfer(&self_addr, &provider, &xlm_out);
        token::Client::new(&env, &token_addr).transfer(&self_addr, &provider, &tok_out);
        Ok((xlm_out, tok_out))
    }

    /// Transfers LP shares (used to lock graduated LP permanently in non-upgradable `TokenLocker`).
    pub fn transfer_lp(
        env: Env,
        token_addr: Address,
        from: Address,
        to: Address,
        lp_amount: i128,
    ) -> Result<(), AmmError> {
        from.require_auth();
        bump_instance(&env);
        if lp_amount <= 0 {
            return Err(AmmError::InvalidAmount);
        }
        let from_key = DataKey::LpBalance(token_addr.clone(), from);
        let from_bal: i128 = env.storage().persistent().get(&from_key).unwrap_or(0);
        if from_bal < lp_amount {
            return Err(AmmError::InsufficientLp);
        }
        env.storage()
            .persistent()
            .set(&from_key, &(from_bal - lp_amount));
        bump_persistent(&env, &from_key);
        Self::credit_lp(&env, &token_addr, &to, lp_amount);
        Ok(())
    }

    /// Exact swap (`xlm_to_token = true`: BUY TOKEN; `false`: SELL TOKEN).
    ///
    /// - Strictly updates the `16`-slot TWAP ring-buffer BEFORE mutating reserves.
    /// - Skips holder discount lookups & StakingPool calls whenever `caller` is `FeeRouter`,
    ///   `LaunchpadFactory`, `pool.staking_pool`, or `strn_staking_pool`.
    /// - Defers `FeeRouter` XLM routing into `pending_router_xlm` when `caller == FeeRouter`
    ///   to keep the Soroban call graph 100% acyclic.
    #[allow(clippy::too_many_arguments)]
    pub fn swap(
        env: Env,
        caller: Address,
        token_addr: Address,
        xlm_to_token: bool,
        amount_in: i128,
        min_out: i128,
        recipient: Address,
        pre_funded: bool,
    ) -> Result<i128, AmmError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        if amount_in <= 0 {
            return Err(AmmError::InvalidAmount);
        }

        let pkey = DataKey::Pool(token_addr.clone());
        let mut pool: PoolInfo = env
            .storage()
            .persistent()
            .get(&pkey)
            .ok_or(AmmError::PoolNotFound)?;

        let is_fee_router = caller == cfg.fee_router;
        let is_launchpad = caller == cfg.launchpad_factory;
        let is_pool_staking = pool.staking_pool.as_ref() == Some(&caller);
        let is_strn_staking = cfg.strn_staking_pool.as_ref() == Some(&caller);
        let is_internal = is_fee_router || is_launchpad || is_pool_staking || is_strn_staking;

        if pre_funded {
            if !is_internal {
                return Err(AmmError::InvalidPreFundedCaller);
            }
        } else {
            caller.require_auth();
        }

        // 1. Update TWAP strictly BEFORE mutating reserves (blocks 1-ledger flash-pump TWAP manipulation)
        Self::update_twap_pre_mutation(&env, &token_addr, pool.reserve_xlm, pool.reserve_tok);

        // 2. Pull SP-weighted fee from StakingPool at most once/hr (skip for ALL internal protocol callers to stay strictly acyclic!)
        let now = env.ledger().timestamp();
        if pool.is_launchpad
            && !is_internal
            && now >= pool.last_fee_sync_ts.saturating_add(FEE_SYNC_INTERVAL_SECS)
        {
            if let Some(sp_addr) = &pool.staking_pool {
                let voted: u32 = env.invoke_contract(
                    sp_addr,
                    &Symbol::new(&env, "get_voted_fee_bps"),
                    vec![&env],
                );
                pool.fee_bps = voted.clamp(MIN_AMM_LAUNCHPAD_FEE_BPS, MAX_AMM_FEE_BPS);
                pool.last_fee_sync_ts = now;
            }
        }

        // 3. Holder discount lookup (SKIPPED for internal protocol contracts => zero re-entrancy)
        let disc_pct: u32 = if is_internal {
            0
        } else {
            let args: Vec<Val> = vec![&env, caller.clone().into_val(&env)];
            env.invoke_contract(&cfg.fee_router, &Symbol::new(&env, "get_discount_pct"), args)
        };

        let self_addr = env.current_contract_address();
        let xlm = token::Client::new(&env, &cfg.xlm_token);
        let tok = token::Client::new(&env, &token_addr);

        let amount_out = if pool.is_launchpad {
            if xlm_to_token {
                let res = amm_launchpad_buy(
                    pool.reserve_xlm,
                    pool.reserve_tok,
                    amount_in,
                    pool.fee_bps,
                    disc_pct,
                )
                .ok_or(AmmError::SlippageExceeded)?;
                if res.user_tok_out < min_out {
                    return Err(AmmError::SlippageExceeded);
                }

                // Pull or verify pre-funded XLM
                if pre_funded {
                    // Verify contract holds at least pool.reserve_xlm + res.user_xlm_paid
                    if xlm.balance(&self_addr) < pool.reserve_xlm + res.user_xlm_paid {
                        return Err(AmmError::InsufficientPreFundedBalance);
                    }
                } else {
                    xlm.transfer(&caller, &self_addr, &res.user_xlm_paid);
                }

                // Update reserves
                pool.reserve_xlm = res.x1;
                pool.reserve_tok = res.y1;
                env.storage().persistent().set(&pkey, &pool);
                bump_persistent(&env, &pkey);

                // Accrue Creator XLM to pull vault
                if res.creator_xlm > 0 {
                    Self::accrue_creator_xlm(&env, &pool.creator, res.creator_xlm);
                }
                // Route Router XLM (acyclic: defer if caller == fee_router, else pass allow_auto_flush = false)
                Self::handle_router_xlm(&env, &cfg, res.router_xlm, is_fee_router);

                // Plain SEP-41 token transfers (NEVER invokes StakingPool!)
                if res.staking_tok > 0 {
                    if let Some(sp_addr) = &pool.staking_pool {
                        tok.transfer(&self_addr, sp_addr, &res.staking_tok);
                    }
                }
                if res.blackhole_tok > 0 {
                    tok.transfer(&self_addr, &cfg.black_hole, &res.blackhole_tok);
                }
                tok.transfer(&self_addr, &recipient, &res.user_tok_out);
                res.user_tok_out
            } else {
                let res = amm_launchpad_sell(
                    pool.reserve_xlm,
                    pool.reserve_tok,
                    amount_in,
                    pool.fee_bps,
                    disc_pct,
                )
                .ok_or(AmmError::SlippageExceeded)?;
                if res.user_xlm_out < min_out {
                    return Err(AmmError::SlippageExceeded);
                }

                if pre_funded {
                    if tok.balance(&self_addr) < pool.reserve_tok + amount_in {
                        return Err(AmmError::InsufficientPreFundedBalance);
                    }
                } else {
                    tok.transfer(&caller, &self_addr, &amount_in);
                }

                pool.reserve_xlm = res.x1;
                pool.reserve_tok = res.y1;
                env.storage().persistent().set(&pkey, &pool);
                bump_persistent(&env, &pkey);

                // Plain SEP-41 token transfers to StakingPool & BlackHole
                if res.staking_tok > 0 {
                    if let Some(sp_addr) = &pool.staking_pool {
                        tok.transfer(&self_addr, sp_addr, &res.staking_tok);
                    }
                }
                if res.blackhole_tok > 0 {
                    tok.transfer(&self_addr, &cfg.black_hole, &res.blackhole_tok);
                }
                // Accrue Creator XLM to pull vault
                if res.creator_xlm > 0 {
                    Self::accrue_creator_xlm(&env, &pool.creator, res.creator_xlm);
                }
                Self::handle_router_xlm(&env, &cfg, res.router_xlm, is_fee_router);
                xlm.transfer(&self_addr, &recipient, &res.user_xlm_out);
                res.user_xlm_out
            }
        } else {
            // Standard non-launchpad pool (0.30% fixed: 25 bps LP + 5 bps FeeRouter)
            let (res_in, res_out) = if xlm_to_token {
                (pool.reserve_xlm, pool.reserve_tok)
            } else {
                (pool.reserve_tok, pool.reserve_xlm)
            };
            let res = amm_standard_swap(res_in, res_out, amount_in, disc_pct)
                .ok_or(AmmError::SlippageExceeded)?;
            if res.amount_out < min_out {
                return Err(AmmError::SlippageExceeded);
            }

            if xlm_to_token {
                if !pre_funded {
                    xlm.transfer(&caller, &self_addr, &res.user_amount_paid);
                }
                pool.reserve_xlm = res.reserve_in_new;
                pool.reserve_tok = res.reserve_out_new;
                env.storage().persistent().set(&pkey, &pool);
                bump_persistent(&env, &pkey);

                Self::handle_router_xlm(&env, &cfg, res.router_fee, is_fee_router);
                tok.transfer(&self_addr, &recipient, &res.amount_out);
            } else {
                if !pre_funded {
                    tok.transfer(&caller, &self_addr, &res.user_amount_paid);
                }
                pool.reserve_tok = res.reserve_in_new;
                pool.reserve_xlm = res.reserve_out_new;
                env.storage().persistent().set(&pkey, &pool);
                bump_persistent(&env, &pkey);

                if res.router_fee > 0 {
                    // Non-XLM fee asset collected into FeeRouter
                    tok.transfer(&self_addr, &cfg.fee_router, &res.router_fee);
                }
                xlm.transfer(&self_addr, &recipient, &res.amount_out);
            }
            res.amount_out
        };

        env.events().publish(
            (symbol_short!("amm"), symbol_short!("swap")),
            (token_addr, xlm_to_token, amount_in, amount_out),
        );
        Ok(amount_out)
    }

    /// Pull-based Creator XLM Claim Center (zero push DoS on deleted Classic accounts).
    pub fn claim_creator_xlm(env: Env, creator: Address) -> Result<i128, AmmError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let key = DataKey::ClaimableXlm(creator.clone());
        let amount: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if amount <= 0 {
            return Err(AmmError::NothingToClaim);
        }
        env.storage().persistent().set(&key, &0i128);
        bump_persistent(&env, &key);

        token::Client::new(&env, &cfg.xlm_token).transfer(
            &env.current_contract_address(),
            &creator,
            &amount,
        );
        env.events()
            .publish((symbol_short!("amm"), symbol_short!("claim")), (creator, amount));
        Ok(amount)
    }

    // ------------------------------------------------------------------------
    // Read-Only Quotes, Reserves & 30-Minute TWAP Oracle
    // ------------------------------------------------------------------------

    pub fn get_pool(env: Env, token_addr: Address) -> Option<PoolInfo> {
        let key = DataKey::Pool(token_addr);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn get_reserves(env: Env, token_addr: Address) -> (i128, i128) {
        match env
            .storage()
            .persistent()
            .get::<DataKey, PoolInfo>(&DataKey::Pool(token_addr))
        {
            Some(p) => (p.reserve_xlm, p.reserve_tok),
            None => (0, 0),
        }
    }

    pub fn lp_balance(env: Env, token_addr: Address, owner: Address) -> i128 {
        let key = DataKey::LpBalance(token_addr, owner);
        env.storage().persistent().get(&key).unwrap_or(0)
    }

    pub fn get_claimable_xlm(env: Env, creator: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::ClaimableXlm(creator))
            .unwrap_or(0)
    }

    pub fn get_spot_price_18(env: Env, token_addr: Address) -> i128 {
        let (x, y) = Self::get_reserves(env, token_addr);
        spot_price_18(x, y)
    }

    /// Quotes exact swap output for `amount_in` (returns `0` if pool unavailable or invalid).
    pub fn quote_swap(
        env: Env,
        token_addr: Address,
        xlm_to_token: bool,
        amount_in: i128,
        disc_pct: u32,
    ) -> i128 {
        let pool = match env
            .storage()
            .persistent()
            .get::<DataKey, PoolInfo>(&DataKey::Pool(token_addr))
        {
            Some(p) => p,
            None => return 0,
        };
        if pool.is_launchpad {
            if xlm_to_token {
                amm_launchpad_buy(
                    pool.reserve_xlm,
                    pool.reserve_tok,
                    amount_in,
                    pool.fee_bps,
                    disc_pct,
                )
                .map(|r| r.user_tok_out)
                .unwrap_or(0)
            } else {
                amm_launchpad_sell(
                    pool.reserve_xlm,
                    pool.reserve_tok,
                    amount_in,
                    pool.fee_bps,
                    disc_pct,
                )
                .map(|r| r.user_xlm_out)
                .unwrap_or(0)
            }
        } else {
            let (rin, rout) = if xlm_to_token {
                (pool.reserve_xlm, pool.reserve_tok)
            } else {
                (pool.reserve_tok, pool.reserve_xlm)
            };
            amm_standard_swap(rin, rout, amount_in, disc_pct)
                .map(|r| r.amount_out)
                .unwrap_or(0)
        }
    }

    /// Returns 30-minute manipulation-resistant TWAP price (XLM per TOKEN scaled by `10^18`).
    /// Enforces the cold-start guard `max(graduation_price, current_twap)` during the first 30m post-graduation.
    pub fn get_twap_30m(env: Env, token_addr: Address) -> i128 {
        let pool = match env
            .storage()
            .persistent()
            .get::<DataKey, PoolInfo>(&DataKey::Pool(token_addr.clone()))
        {
            Some(p) => p,
            None => return 0,
        };
        let twap_state = match env
            .storage()
            .persistent()
            .get::<DataKey, TwapState>(&DataKey::Twap(token_addr))
        {
            Some(t) => t,
            None => return spot_price_18(pool.reserve_xlm, pool.reserve_tok),
        };

        let now = env.ledger().timestamp();
        let cur_spot = spot_price_18(pool.reserve_xlm, pool.reserve_tok);
        let cum_now = if now > twap_state.last_ts {
            let dt = (now - twap_state.last_ts) as i128;
            twap_state.last_cum_price.wrapping_add(cur_spot.wrapping_mul(dt))
        } else {
            twap_state.last_cum_price
        };

        let target_ts = now.saturating_sub(TWAP_WINDOW_SECS);
        let mut best_obs: Option<Observation> = None;
        let mut oldest_obs: Option<Observation> = None;

        let n = twap_state.count;
        for i in 0..n {
            let ob = twap_state.obs.get(i).unwrap();
            match &oldest_obs {
                None => oldest_obs = Some(ob.clone()),
                Some(old) if ob.ts < old.ts => oldest_obs = Some(ob.clone()),
                _ => {}
            }
            if ob.ts <= target_ts {
                match &best_obs {
                    None => best_obs = Some(ob),
                    Some(prev) if ob.ts > prev.ts => best_obs = Some(ob),
                    _ => {}
                }
            }
        }

        let ref_obs = best_obs.or(oldest_obs);
        let raw_twap = match ref_obs {
            Some(ob) if now > ob.ts => {
                let dt = (now - ob.ts) as i128;
                cum_now.wrapping_sub(ob.cum_price) / dt
            }
            _ => cur_spot,
        };

        if pool.is_launchpad && now < pool.graduation_ts.saturating_add(TWAP_WINDOW_SECS) {
            raw_twap.max(pool.graduation_price_18)
        } else {
            raw_twap
        }
    }

    // ------------------------------------------------------------------------
    // Internal Helpers
    // ------------------------------------------------------------------------

    fn load_config(env: &Env) -> Result<AmmConfig, AmmError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(AmmError::NotInitialized)
    }

    fn credit_lp(env: &Env, token_addr: &Address, owner: &Address, amount: i128) {
        let key = DataKey::LpBalance(token_addr.clone(), owner.clone());
        let cur: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &(cur + amount));
        bump_persistent(env, &key);
    }

    fn accrue_creator_xlm(env: &Env, creator: &Address, amount: i128) {
        let key = DataKey::ClaimableXlm(creator.clone());
        let cur: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &(cur + amount));
        bump_persistent(env, &key);
    }

    fn handle_router_xlm(env: &Env, cfg: &AmmConfig, router_xlm: i128, is_fee_router_caller: bool) {
        let pending: i128 = env
            .storage()
            .instance()
            .get(&DataKey::PendingRouterXlm)
            .unwrap_or(0);
        if is_fee_router_caller {
            // Defer routing so FeeRouter.flush_buyback() -> SaturnAMM.swap() NEVER re-enters FeeRouter.
            if router_xlm > 0 {
                env.storage()
                    .instance()
                    .set(&DataKey::PendingRouterXlm, &(pending + router_xlm));
            }
            return;
        }
        let total = router_xlm + pending;
        if total > 0 {
            if pending > 0 {
                env.storage()
                    .instance()
                    .set(&DataKey::PendingRouterXlm, &0i128);
            }
            token::Client::new(env, &cfg.xlm_token).transfer(
                &env.current_contract_address(),
                &cfg.fee_router,
                &total,
            );
            // SaturnAMM ALWAYS passes allow_auto_flush = false (acyclic guarantee!)
            let args: Vec<Val> = vec![env, total.into_val(env), false.into_val(env)];
            env.invoke_contract::<Val>(&cfg.fee_router, &Symbol::new(env, "route_xlm"), args);
        }
    }

    fn init_twap(env: &Env, token_addr: &Address, now: u64) {
        let mut obs = Vec::new(env);
        obs.push_back(Observation {
            ts: now,
            cum_price: 0,
        });
        let state = TwapState {
            obs,
            head: 0,
            count: 1,
            last_ts: now,
            last_cum_price: 0,
        };
        let key = DataKey::Twap(token_addr.clone());
        env.storage().persistent().set(&key, &state);
        bump_persistent(env, &key);
    }

    /// Updates cumulative price strictly BEFORE mutating pool reserves.
    fn update_twap_pre_mutation(
        env: &Env,
        token_addr: &Address,
        prev_reserve_xlm: i128,
        prev_reserve_tok: i128,
    ) {
        let key = DataKey::Twap(token_addr.clone());
        let mut state: TwapState = match env.storage().persistent().get(&key) {
            Some(s) => s,
            None => return,
        };
        let now = env.ledger().timestamp();
        if now <= state.last_ts {
            return;
        }
        let prev_spot = spot_price_18(prev_reserve_xlm, prev_reserve_tok);
        let dt = (now - state.last_ts) as i128;
        let new_cum = state
            .last_cum_price
            .wrapping_add(prev_spot.wrapping_mul(dt));
        state.last_ts = now;
        state.last_cum_price = new_cum;

        let head_obs = state.obs.get(state.head).unwrap();
        if now >= head_obs.ts.saturating_add(TWAP_MIN_SPACING_SECS) {
            let new_obs = Observation {
                ts: now,
                cum_price: new_cum,
            };
            if state.count < TWAP_SLOTS {
                state.obs.push_back(new_obs);
                state.head = state.count;
                state.count += 1;
            } else {
                let next_head = (state.head + 1) % TWAP_SLOTS;
                state.obs.set(next_head, new_obs);
                state.head = next_head;
            }
        }

        env.storage().persistent().set(&key, &state);
        bump_persistent(env, &key);
    }
}
