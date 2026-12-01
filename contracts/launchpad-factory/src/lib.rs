#![no_std]

//! Saturn LaunchpadFactory — Fair-Launch Engine, Ceiling-Safe Bonding Curves & Post-Grad TWAP Queue.
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Flagship `STRN` (21M, `50,000 XLM` net target, `0%` grad fee, pinned #1) &
//!   Standard Launchpad Tokens (1B, `30,000 XLM` net target, `2%` = `600 XLM` grad fee).
//! - Ceiling-safe virtual reserves (`x0 = 132_352_941_177`, `y0 = 7_205_882_352_950_000`) guarantee
//!   exact `0` stroop overflow across all buy/sell sequences and `P_end == P_amm` (`0.00%` arb gap).
//! - Atomic partial-fill & excess XLM refund at exact net `x_target`, sweeping residual curve
//!   rounding dust (`T_curve - tokens_sold`) directly to `BlackHole`.
//! - `100%` initial LP locked permanently in non-upgradable `TokenLocker` (`0 XLM`).
//! - 20-week weekly creator vesting (`5%`/wk) + pull-based `claimable_xlm[creator]` vault.
//! - Post-Graduation `0.20%` TWAP-Dripped Buyback Queue (`<= 0.50%` pool XLM reserve,
//!   `>= 15m` cooldown, `spot <= twap_30m * 1.02` -> `BlackHole`), piggybacked opportunistically
//!   on `StakingPool` interactions and callable permissionlessly.

use saturn_math::{
    mul_div_floor, quote_curve_buy, quote_curve_sell, BUYBACK_MAX_RESERVE_BPS,
    INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, LAUNCH_CREATION_FEE_XLM,
    PERSISTENT_BUMP_AMOUNT, PERSISTENT_LIFETIME_THRESHOLD, POST_GRAD_FLUSH_COOLDOWN_SECS,
    STD_GRAD_FEE_CREATOR, STD_GRAD_FEE_ROUTER, STD_MIN_EFFECTIVE_SP, STD_TOTAL_SUPPLY, STD_T_AMM,
    STD_T_CURVE, STD_T_STAKING, STD_T_VESTING, STD_X0, STD_X_AMM, STD_X_TARGET, STD_Y0,
    STRN_GRAD_FEE_CREATOR, STRN_GRAD_FEE_ROUTER, STRN_MIN_EFFECTIVE_SP, STRN_TOTAL_SUPPLY,
    STRN_T_AMM, STRN_T_CURVE, STRN_T_STAKING, STRN_T_VESTING, STRN_X0, STRN_X_AMM, STRN_X_TARGET,
    STRN_Y0, TWAP_SLIPPAGE_BPS, VESTING_WEEKS, WEEK_SECS,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, BytesN,
    Env, IntoVal, String, Symbol, Val, Vec,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum LaunchpadError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    Unauthorized = 3,
    StrnAlreadyLaunched = 4,
    LaunchNotFound = 5,
    AlreadyGraduated = 6,
    NotGraduated = 7,
    InvalidAmount = 8,
    SlippageExceeded = 9,
    NothingToClaim = 10,
    BuybackBufferEmpty = 11,
    BuybackCooldownActive = 12,
    TwapGuardTriggered = 13,
    PoolUnavailable = 14,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FactoryConfig {
    pub governance: Address,
    pub foundation: Address,
    pub xlm_token: Address,
    pub fee_router: Address,
    pub black_hole: Address,
    pub token_locker: Address,
    pub saturn_amm: Address,
    pub token_wasm_hash: BytesN<32>,
    pub staking_pool_wasm_hash: BytesN<32>,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchCurve {
    pub launch_id: u64,
    pub token: Address,
    pub creator: Address,
    pub is_strn: bool,
    pub x_cur: i128,
    pub y_cur: i128,
    pub x_raised: i128,
    pub x_target: i128,
    pub t_curve: i128,
    pub tokens_sold: i128,
    pub t_amm: i128,
    pub t_staking: i128,
    pub t_vesting: i128,
    pub buyback_xlm_buffer: i128,
    pub graduated: bool,
    pub graduated_at: u64,
    pub staking_pool: Option<Address>,
    pub lp_lock_id: u64,
    pub vesting_claimed: i128,
    pub last_post_grad_flush_ts: u64,
    pub dust_swept_to_blackhole: i128,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    NextLaunchId,
    StrnToken,
    Launch(Address),
    LaunchById(u64),
    ClaimableXlm(Address),
    /// Test-only optional pre-deployed StakingPool address for graduation without WASM upload.
    PredeployedStakingPool(Address),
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

#[contract]
pub struct LaunchpadFactory;

#[contractimpl]
impl LaunchpadFactory {
    #[allow(clippy::too_many_arguments)]
    pub fn initialize(
        env: Env,
        governance: Address,
        foundation: Address,
        xlm_token: Address,
        fee_router: Address,
        black_hole: Address,
        token_locker: Address,
        saturn_amm: Address,
        token_wasm_hash: BytesN<32>,
        staking_pool_wasm_hash: BytesN<32>,
    ) -> Result<(), LaunchpadError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(LaunchpadError::AlreadyInitialized);
        }
        let cfg = FactoryConfig {
            governance,
            foundation,
            xlm_token,
            fee_router,
            black_hole,
            token_locker,
            saturn_amm,
            token_wasm_hash,
            staking_pool_wasm_hash,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        env.storage().instance().set(&DataKey::NextLaunchId, &1u64);
        bump_instance(&env);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), LaunchpadError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    /// Permissionless launch creation (`50 XLM` minus holder discount -> `FeeRouter`; `0 XLM` for `STRN` genesis).
    /// Deploys a fixed-supply `decimals = 7` `SaturnToken` atomically via `deploy_contract`.
    pub fn create_launch(
        env: Env,
        creator: Address,
        name: String,
        symbol: String,
        metadata_uri: String,
        is_strn_genesis: bool,
    ) -> Result<Address, LaunchpadError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        if is_strn_genesis {
            if creator != cfg.foundation && creator != cfg.governance {
                return Err(LaunchpadError::Unauthorized);
            }
            if env.storage().instance().has(&DataKey::StrnToken) {
                return Err(LaunchpadError::StrnAlreadyLaunched);
            }
        } else {
            Self::charge_creation_fee(&env, &cfg, &creator);
        }

        let launch_id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextLaunchId)
            .unwrap_or(1);

        let total_supply = if is_strn_genesis {
            STRN_TOTAL_SUPPLY
        } else {
            STD_TOTAL_SUPPLY
        };

        let mut salt_bytes = [0u8; 32];
        salt_bytes[0..8].copy_from_slice(&launch_id.to_be_bytes());
        salt_bytes[8..12].copy_from_slice(b"STOK");
        let salt = BytesN::from_array(&env, &salt_bytes);

        let self_addr = env.current_contract_address();
        let token_addr = env.deployer().with_current_contract(salt).deploy_v2(
            cfg.token_wasm_hash.clone(),
            (
                name,
                symbol,
                total_supply,
                self_addr.clone(),
                creator.clone(),
                self_addr,
                metadata_uri,
                cfg.black_hole.clone(),
            ),
        );

        Self::register_curve(&env, launch_id, token_addr.clone(), creator, is_strn_genesis);
        Ok(token_addr)
    }

    /// Test helper: registers a launch using pre-registered `SaturnToken` and `StakingPool`
    /// contract instances so full multi-contract `cargo test` runs without pre-built WASM files.
    #[cfg(any(test, feature = "testutils"))]
    pub fn create_launch_predeployed(
        env: Env,
        creator: Address,
        token_addr: Address,
        staking_pool_addr: Address,
        is_strn_genesis: bool,
    ) -> Result<Address, LaunchpadError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        if is_strn_genesis {
            if creator != cfg.foundation && creator != cfg.governance {
                return Err(LaunchpadError::Unauthorized);
            }
            if env.storage().instance().has(&DataKey::StrnToken) {
                return Err(LaunchpadError::StrnAlreadyLaunched);
            }
        } else {
            Self::charge_creation_fee(&env, &cfg, &creator);
        }

        let launch_id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextLaunchId)
            .unwrap_or(1);

        env.storage().persistent().set(
            &DataKey::PredeployedStakingPool(token_addr.clone()),
            &staking_pool_addr,
        );
        Self::register_curve(&env, launch_id, token_addr.clone(), creator, is_strn_genesis);
        Ok(token_addr)
    }

    // ------------------------------------------------------------------------
    // Bonding Curve Buy & Sell (Exact Ceiling-Safe + Atomic Partial-Fill Grad)
    // ------------------------------------------------------------------------

    /// Buys tokens along the bonding curve. Returns `(tokens_out, user_xlm_paid, xlm_refunded, graduated)`.
    pub fn buy(
        env: Env,
        buyer: Address,
        token_addr: Address,
        max_xlm_in: i128,
        min_tokens_out: i128,
    ) -> Result<(i128, i128, i128, bool), LaunchpadError> {
        buyer.require_auth();
        bump_instance(&env);
        if max_xlm_in <= 0 {
            return Err(LaunchpadError::InvalidAmount);
        }
        let cfg = Self::load_config(&env)?;
        let key = DataKey::Launch(token_addr.clone());
        let mut curve: LaunchCurve = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(LaunchpadError::LaunchNotFound)?;
        if curve.graduated {
            return Err(LaunchpadError::AlreadyGraduated);
        }

        let disc_pct = Self::query_discount_pct(&env, &cfg.fee_router, &buyer);
        let q = quote_curve_buy(
            curve.x_cur,
            curve.y_cur,
            curve.x_raised,
            curve.x_target,
            max_xlm_in,
            disc_pct,
        )
        .ok_or(LaunchpadError::SlippageExceeded)?;

        if q.tokens_out < min_tokens_out {
            return Err(LaunchpadError::SlippageExceeded);
        }
        // Solvency guard: monotonic ceiling math ensures tokens_sold <= t_curve unconditionally.
        assert!(
            curve.tokens_sold + q.tokens_out <= curve.t_curve,
            "curve solvency invariant violated"
        );

        let self_addr = env.current_contract_address();
        let xlm = token::Client::new(&env, &cfg.xlm_token);
        let tok = token::Client::new(&env, &token_addr);

        // Pull strictly `q.user_xlm_paid` (exact excess `q.xlm_refunded` remains in buyer's wallet!)
        xlm.transfer(&buyer, &self_addr, &q.user_xlm_paid);

        // Update curve reserves & accounting
        curve.x_cur += q.dx_accepted_net;
        curve.y_cur = q.y_new;
        curve.x_raised += q.dx_accepted_net;
        curve.tokens_sold += q.tokens_out;
        curve.buyback_xlm_buffer += q.buyback_xlm;

        // Accrue 30 bps Creator fee to pull-based claimable_xlm[creator]
        if q.creator_xlm > 0 {
            Self::accrue_creator_xlm(&env, &curve.creator, q.creator_xlm);
        }

        // Route 50 bps (discounted) to FeeRouter (non-AMM caller => allow opportunistic STRN buyback!)
        if q.router_xlm > 0 {
            Self::route_xlm(&env, &cfg, q.router_xlm);
        }

        // Deliver bought tokens to buyer
        tok.transfer(&self_addr, &buyer, &q.tokens_out);

        let graduated = if q.will_graduate {
            Self::graduate_inner(&env, &cfg, &mut curve);
            true
        } else {
            false
        };

        env.storage().persistent().set(&key, &curve);
        bump_persistent(&env, &key);

        env.events().publish(
            (symbol_short!("lpad"), symbol_short!("buy")),
            (token_addr, buyer, q.user_xlm_paid, q.tokens_out, graduated),
        );
        Ok((q.tokens_out, q.user_xlm_paid, q.xlm_refunded, graduated))
    }

    /// Sells tokens back to the bonding curve prior to graduation.
    pub fn sell(
        env: Env,
        seller: Address,
        token_addr: Address,
        token_amount: i128,
        min_xlm_out: i128,
    ) -> Result<i128, LaunchpadError> {
        seller.require_auth();
        bump_instance(&env);
        if token_amount <= 0 {
            return Err(LaunchpadError::InvalidAmount);
        }
        let cfg = Self::load_config(&env)?;
        let key = DataKey::Launch(token_addr.clone());
        let mut curve: LaunchCurve = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(LaunchpadError::LaunchNotFound)?;
        if curve.graduated {
            return Err(LaunchpadError::AlreadyGraduated);
        }

        let disc_pct = Self::query_discount_pct(&env, &cfg.fee_router, &seller);
        let q = quote_curve_sell(
            curve.x_cur,
            curve.y_cur,
            curve.x_raised,
            token_amount,
            disc_pct,
        )
        .ok_or(LaunchpadError::SlippageExceeded)?;

        if q.user_xlm_out < min_xlm_out {
            return Err(LaunchpadError::SlippageExceeded);
        }

        let self_addr = env.current_contract_address();
        token::Client::new(&env, &token_addr).transfer(&seller, &self_addr, &token_amount);

        curve.x_cur = q.x_new;
        curve.y_cur += token_amount;
        curve.x_raised -= q.dx_gross;
        curve.tokens_sold -= token_amount;
        curve.buyback_xlm_buffer += q.buyback_xlm;

        env.storage().persistent().set(&key, &curve);
        bump_persistent(&env, &key);

        if q.creator_xlm > 0 {
            Self::accrue_creator_xlm(&env, &curve.creator, q.creator_xlm);
        }
        if q.router_xlm > 0 {
            Self::route_xlm(&env, &cfg, q.router_xlm);
        }
        token::Client::new(&env, &cfg.xlm_token).transfer(&self_addr, &seller, &q.user_xlm_out);

        env.events().publish(
            (symbol_short!("lpad"), symbol_short!("sell")),
            (token_addr, seller, token_amount, q.user_xlm_out),
        );
        Ok(q.user_xlm_out)
    }

    // ------------------------------------------------------------------------
    // Post-Graduation TWAP-Dripped Buyback Queue (`0.20%` Curve Buffer -> BlackHole)
    // ------------------------------------------------------------------------

    /// Permissionless flush of the post-graduation `0.20%` curve XLM buyback queue:
    /// - Cap: `<= 0.50%` of the pool's XLM reserve per flush
    /// - Cooldown: `>= 15 minutes` (`900s`) between flushes
    /// - Guard: `spot <= twap_30m * 1.02`
    /// - Locks `100%` of bought tokens in immutable `BlackHole`.
    pub fn flush_post_grad_buyback(env: Env, token_addr: Address) -> Result<i128, LaunchpadError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        Self::flush_post_grad_inner(&env, &cfg, token_addr, false)
    }

    /// Non-reverting opportunistic flush piggybacked on `StakingPool.claim_rewards()` / `stake()`.
    pub fn piggyback_post_grad_buyback(env: Env, token_addr: Address) -> i128 {
        bump_instance(&env);
        let cfg = match Self::load_config(&env) {
            Ok(c) => c,
            Err(_) => return 0,
        };
        Self::flush_post_grad_inner(&env, &cfg, token_addr, true).unwrap_or(0)
    }

    // ------------------------------------------------------------------------
    // 20-Week Creator Vesting & Pull-Based Creator XLM Claim Center
    // ------------------------------------------------------------------------

    /// Claims vested creator tokens (`5% / week` over 20 weeks starting at graduation).
    pub fn claim_creator_vesting(env: Env, token_addr: Address) -> Result<i128, LaunchpadError> {
        bump_instance(&env);
        let key = DataKey::Launch(token_addr.clone());
        let mut curve: LaunchCurve = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(LaunchpadError::LaunchNotFound)?;
        if !curve.graduated {
            return Err(LaunchpadError::NotGraduated);
        }
        curve.creator.require_auth();

        let now = env.ledger().timestamp();
        let elapsed_weeks = now.saturating_sub(curve.graduated_at) / WEEK_SECS;
        let vested_weeks = elapsed_weeks.min(VESTING_WEEKS);
        let vested_total = mul_div_floor(curve.t_vesting, vested_weeks as i128, VESTING_WEEKS as i128);
        let claimable = vested_total.saturating_sub(curve.vesting_claimed);
        if claimable <= 0 {
            return Err(LaunchpadError::NothingToClaim);
        }

        curve.vesting_claimed += claimable;
        env.storage().persistent().set(&key, &curve);
        bump_persistent(&env, &key);

        token::Client::new(&env, &token_addr).transfer(
            &env.current_contract_address(),
            &curve.creator,
            &claimable,
        );
        env.events().publish(
            (symbol_short!("lpad"), symbol_short!("vest")),
            (token_addr, curve.creator, claimable),
        );
        Ok(claimable)
    }

    /// Pull-based Creator XLM claim (Curve `30 bps` fees + `200 XLM` graduation bonus).
    pub fn claim_creator_xlm(env: Env, creator: Address) -> Result<i128, LaunchpadError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let key = DataKey::ClaimableXlm(creator.clone());
        let amount: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if amount <= 0 {
            return Err(LaunchpadError::NothingToClaim);
        }
        env.storage().persistent().set(&key, &0i128);
        bump_persistent(&env, &key);

        token::Client::new(&env, &cfg.xlm_token).transfer(
            &env.current_contract_address(),
            &creator,
            &amount,
        );
        env.events()
            .publish((symbol_short!("lpad"), symbol_short!("claim")), (creator, amount));
        Ok(amount)
    }

    // ------------------------------------------------------------------------
    // Read-Only Getters
    // ------------------------------------------------------------------------

    pub fn get_launch(env: Env, token_addr: Address) -> Option<LaunchCurve> {
        let key = DataKey::Launch(token_addr);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn get_launch_token_by_id(env: Env, launch_id: u64) -> Option<Address> {
        let key = DataKey::LaunchById(launch_id);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn get_strn_token(env: Env) -> Option<Address> {
        bump_instance(&env);
        env.storage().instance().get(&DataKey::StrnToken)
    }

    pub fn get_claimable_xlm(env: Env, creator: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::ClaimableXlm(creator))
            .unwrap_or(0)
    }

    pub fn launch_count(env: Env) -> u64 {
        bump_instance(&env);
        env.storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::NextLaunchId)
            .unwrap_or(1)
            .saturating_sub(1)
    }

    // ------------------------------------------------------------------------
    // Internal Helpers
    // ------------------------------------------------------------------------

    fn load_config(env: &Env) -> Result<FactoryConfig, LaunchpadError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(LaunchpadError::NotInitialized)
    }

    fn query_discount_pct(env: &Env, fee_router: &Address, user: &Address) -> u32 {
        let args: Vec<Val> = vec![env, user.clone().into_val(env)];
        env.invoke_contract(fee_router, &Symbol::new(env, "get_discount_pct"), args)
    }

    fn route_xlm(env: &Env, cfg: &FactoryConfig, amount: i128) {
        if amount <= 0 {
            return;
        }
        token::Client::new(env, &cfg.xlm_token).transfer(
            &env.current_contract_address(),
            &cfg.fee_router,
            &amount,
        );
        // Non-AMM caller => allow opportunistic self-driving TWAP buyback flush
        let args: Vec<Val> = vec![env, amount.into_val(env), true.into_val(env)];
        env.invoke_contract::<Val>(&cfg.fee_router, &Symbol::new(env, "route_xlm"), args);
    }

    fn charge_creation_fee(env: &Env, cfg: &FactoryConfig, creator: &Address) {
        let disc = Self::query_discount_pct(env, &cfg.fee_router, creator);
        let fee = mul_div_floor(LAUNCH_CREATION_FEE_XLM, (100 - disc.min(35)) as i128, 100);
        if fee > 0 {
            token::Client::new(env, &cfg.xlm_token).transfer(creator, &cfg.fee_router, &fee);
            let args: Vec<Val> = vec![env, fee.into_val(env), true.into_val(env)];
            env.invoke_contract::<Val>(&cfg.fee_router, &Symbol::new(env, "route_xlm"), args);
        }
    }

    fn accrue_creator_xlm(env: &Env, creator: &Address, amount: i128) {
        let key = DataKey::ClaimableXlm(creator.clone());
        let cur: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &(cur + amount));
        bump_persistent(env, &key);
    }

    fn register_curve(
        env: &Env,
        launch_id: u64,
        token_addr: Address,
        creator: Address,
        is_strn: bool,
    ) {
        let curve = if is_strn {
            LaunchCurve {
                launch_id,
                token: token_addr.clone(),
                creator: creator.clone(),
                is_strn: true,
                x_cur: STRN_X0,
                y_cur: STRN_Y0,
                x_raised: 0,
                x_target: STRN_X_TARGET,
                t_curve: STRN_T_CURVE,
                tokens_sold: 0,
                t_amm: STRN_T_AMM,
                t_staking: STRN_T_STAKING,
                t_vesting: STRN_T_VESTING,
                buyback_xlm_buffer: 0,
                graduated: false,
                graduated_at: 0,
                staking_pool: None,
                lp_lock_id: 0,
                vesting_claimed: 0,
                last_post_grad_flush_ts: 0,
                dust_swept_to_blackhole: 0,
            }
        } else {
            LaunchCurve {
                launch_id,
                token: token_addr.clone(),
                creator: creator.clone(),
                is_strn: false,
                x_cur: STD_X0,
                y_cur: STD_Y0,
                x_raised: 0,
                x_target: STD_X_TARGET,
                t_curve: STD_T_CURVE,
                tokens_sold: 0,
                t_amm: STD_T_AMM,
                t_staking: STD_T_STAKING,
                t_vesting: STD_T_VESTING,
                buyback_xlm_buffer: 0,
                graduated: false,
                graduated_at: 0,
                staking_pool: None,
                lp_lock_id: 0,
                vesting_claimed: 0,
                last_post_grad_flush_ts: 0,
                dust_swept_to_blackhole: 0,
            }
        };

        let key = DataKey::Launch(token_addr.clone());
        env.storage().persistent().set(&key, &curve);
        bump_persistent(env, &key);

        let id_key = DataKey::LaunchById(launch_id);
        env.storage().persistent().set(&id_key, &token_addr);
        bump_persistent(env, &id_key);

        env.storage()
            .instance()
            .set(&DataKey::NextLaunchId, &(launch_id + 1));
        if is_strn {
            env.storage()
                .instance()
                .set(&DataKey::StrnToken, &token_addr);
        }

        env.events().publish(
            (symbol_short!("lpad"), symbol_short!("launch")),
            (launch_id, token_addr, creator, is_strn),
        );
    }

    fn graduate_inner(env: &Env, cfg: &FactoryConfig, curve: &mut LaunchCurve) {
        let now = env.ledger().timestamp();
        let self_addr = env.current_contract_address();
        let tok = token::Client::new(env, &curve.token);
        let xlm = token::Client::new(env, &cfg.xlm_token);

        curve.graduated = true;
        curve.graduated_at = now;
        curve.last_post_grad_flush_ts = now;

        // 1. Sweep residual curve rounding dust (T_curve - tokens_sold >= 0) directly to BlackHole
        let dust = curve.t_curve - curve.tokens_sold;
        assert!(dust >= 0, "negative curve dust");
        if dust > 0 {
            tok.transfer(&self_addr, &cfg.black_hole, &dust);
            curve.dust_swept_to_blackhole = dust;
        }

        // 2. Graduation fee (`600 XLM` = `400 FeeRouter + 200 Creator` for standard; `0` for STRN)
        let (grad_router_fee, grad_creator_fee, x_amm) = if curve.is_strn {
            (STRN_GRAD_FEE_ROUTER, STRN_GRAD_FEE_CREATOR, STRN_X_AMM)
        } else {
            (STD_GRAD_FEE_ROUTER, STD_GRAD_FEE_CREATOR, STD_X_AMM)
        };
        if grad_creator_fee > 0 {
            Self::accrue_creator_xlm(env, &curve.creator, grad_creator_fee);
        }
        if grad_router_fee > 0 {
            Self::route_xlm(env, cfg, grad_router_fee);
        }

        // 3. Deploy & initialize StakingPool (or use predeployed test instance)
        let staking_pool = if let Some(pre) = env
            .storage()
            .persistent()
            .get::<DataKey, Address>(&DataKey::PredeployedStakingPool(curve.token.clone()))
        {
            pre
        } else {
            let min_eff_sp = if curve.is_strn {
                STRN_MIN_EFFECTIVE_SP
            } else {
                STD_MIN_EFFECTIVE_SP
            };
            let mut salt_bytes = [0u8; 32];
            salt_bytes[0..8].copy_from_slice(&curve.launch_id.to_be_bytes());
            salt_bytes[8..12].copy_from_slice(b"STKP");
            let salt = BytesN::from_array(env, &salt_bytes);
            env.deployer().with_current_contract(salt).deploy_v2(
                cfg.staking_pool_wasm_hash.clone(),
                (
                    cfg.governance.clone(),
                    curve.token.clone(),
                    cfg.xlm_token.clone(),
                    cfg.saturn_amm.clone(),
                    self_addr.clone(),
                    min_eff_sp,
                ),
            )
        };

        // Link StakingPool on SaturnToken for transfer() auto-TTL bumps
        let link_args: Vec<Val> = vec![env, staking_pool.clone().into_val(env)];
        env.invoke_contract::<Val>(&curve.token, &Symbol::new(env, "set_staking_pool"), link_args);

        // Transfer 30% staking seed and initialize StakingPool atomically
        tok.transfer(&self_addr, &staking_pool, &curve.t_staking);
        let init_sp_args: Vec<Val> = vec![env, curve.t_staking.into_val(env)];
        env.invoke_contract::<Val>(&staking_pool, &Symbol::new(env, "init_pool"), init_sp_args);
        curve.staking_pool = Some(staking_pool.clone());

        // If STRN genesis, register STRN StakingPool on SaturnAMM
        if curve.is_strn {
            let set_strn_args: Vec<Val> = vec![
                env,
                self_addr.clone().into_val(env),
                staking_pool.clone().into_val(env),
            ];
            env.invoke_contract::<Val>(
                &cfg.saturn_amm,
                &Symbol::new(env, "set_strn_staking_pool"),
                set_strn_args,
            );
        }

        // 4. Seed SaturnAMM at exact P_end == P_amm (zero arb gap!) and mint 100% LP directly to TokenLocker
        xlm.transfer(&self_addr, &cfg.saturn_amm, &x_amm);
        tok.transfer(&self_addr, &cfg.saturn_amm, &curve.t_amm);

        let create_pool_args: Vec<Val> = vec![
            env,
            curve.token.clone().into_val(env),
            curve.creator.clone().into_val(env),
            staking_pool.into_val(env),
            x_amm.into_val(env),
            curve.t_amm.into_val(env),
            cfg.token_locker.clone().into_val(env), // 100% initial LP minted directly to immutable TokenLocker
        ];
        let initial_lp: i128 = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "create_launchpad_pool"),
            create_pool_args,
        );

        // Register permanent LP lock record in immutable TokenLocker (0 XLM fee for LaunchpadFactory)
        let lock_args: Vec<Val> = vec![
            env,
            self_addr.into_val(env),
            cfg.saturn_amm.clone().into_val(env),
            curve.token.clone().into_val(env),
            initial_lp.into_val(env),
        ];
        let lock_id: u64 = env.invoke_contract(
            &cfg.token_locker,
            &Symbol::new(env, "lock_amm_lp_permanent"),
            lock_args,
        );
        curve.lp_lock_id = lock_id;

        // Note: `curve.buyback_xlm_buffer` is intentionally NOT market-bought here — it drips via
        // `flush_post_grad_buyback()` (<= 0.50% XLM reserve, >= 15m interval, spot <= twap * 1.02).
        env.events().publish(
            (symbol_short!("lpad"), symbol_short!("grad")),
            (curve.token.clone(), x_amm, curve.t_amm, initial_lp, lock_id),
        );
    }

    fn flush_post_grad_inner(
        env: &Env,
        cfg: &FactoryConfig,
        token_addr: Address,
        opportunistic: bool,
    ) -> Result<i128, LaunchpadError> {
        let key = DataKey::Launch(token_addr.clone());
        let mut curve: LaunchCurve = match env.storage().persistent().get(&key) {
            Some(c) => c,
            None => {
                return if opportunistic {
                    Ok(0)
                } else {
                    Err(LaunchpadError::LaunchNotFound)
                }
            }
        };

        if !curve.graduated {
            return if opportunistic {
                Ok(0)
            } else {
                Err(LaunchpadError::NotGraduated)
            };
        }
        if curve.buyback_xlm_buffer <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(LaunchpadError::BuybackBufferEmpty)
            };
        }

        let now = env.ledger().timestamp();
        if now < curve
            .last_post_grad_flush_ts
            .saturating_add(POST_GRAD_FLUSH_COOLDOWN_SECS)
        {
            return if opportunistic {
                Ok(0)
            } else {
                Err(LaunchpadError::BuybackCooldownActive)
            };
        }

        let (xlm_res, tok_res): (i128, i128) = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "get_reserves"),
            vec![env, token_addr.clone().into_val(env)],
        );
        if xlm_res <= 0 || tok_res <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(LaunchpadError::PoolUnavailable)
            };
        }

        // Guard: spot <= twap_30m * 1.02
        let spot_18: i128 = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "get_spot_price_18"),
            vec![env, token_addr.clone().into_val(env)],
        );
        let twap_18: i128 = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "get_twap_30m"),
            vec![env, token_addr.clone().into_val(env)],
        );
        let max_spot = mul_div_floor(twap_18, 10_000 + TWAP_SLIPPAGE_BPS, 10_000);
        if twap_18 <= 0 || spot_18 > max_spot {
            return if opportunistic {
                Ok(0)
            } else {
                Err(LaunchpadError::TwapGuardTriggered)
            };
        }

        // Cap spend to <= 0.50% of pool XLM reserve
        let max_spend = mul_div_floor(xlm_res, BUYBACK_MAX_RESERVE_BPS, 10_000);
        let xlm_to_spend = curve.buyback_xlm_buffer.min(max_spend);
        if xlm_to_spend <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(LaunchpadError::PoolUnavailable)
            };
        }

        // Update state BEFORE invoking SaturnAMM
        curve.buyback_xlm_buffer -= xlm_to_spend;
        curve.last_post_grad_flush_ts = now;
        env.storage().persistent().set(&key, &curve);
        bump_persistent(env, &key);

        let self_addr = env.current_contract_address();
        token::Client::new(env, &cfg.xlm_token).transfer(&self_addr, &cfg.saturn_amm, &xlm_to_spend);

        let swap_args: Vec<Val> = vec![
            env,
            self_addr.into_val(env),
            token_addr.clone().into_val(env),
            true.into_val(env), // xlm_to_token
            xlm_to_spend.into_val(env),
            1i128.into_val(env), // spot already guarded <= twap * 1.02
            cfg.black_hole.clone().into_val(env), // 100% locked in BlackHole
            true.into_val(env),  // pre_funded = true
        ];
        let tokens_bought: i128 =
            env.invoke_contract(&cfg.saturn_amm, &Symbol::new(env, "swap"), swap_args);

        env.events().publish(
            (symbol_short!("lpad"), symbol_short!("pg_buy")),
            (token_addr, xlm_to_spend, tokens_bought),
        );
        Ok(tokens_bought)
    }
}
