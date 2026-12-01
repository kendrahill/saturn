#![no_std]

//! Saturn FeeRouter — Ecosystem Revenue Split & Self-Driving TWAP-Guarded Buybacks.
//!
//! - Incoming XLM: `80%` Saturn Foundation (liquid XLM) / `20%` ALWAYS queued into
//!   `buyback_xlm_buffer` (never invoking `SaturnAMM` when called by `SaturnAMM`,
//!   guaranteeing zero Soroban re-entrancy).
//! - Self-Driving On-Chain Buybacks (Zero Keeper Bot Needed):
//!   Whenever `route_xlm(amount, allow_auto_flush = true)` is called by a non-`SaturnAMM`
//!   contract (`LaunchpadFactory`, `TokenLocker`, `NFTFactory`, `Marketplace`, `XLMRegistry`,
//!   `AirdropHub`) and `now >= last_flush + 600`, it opportunistically executes
//!   `flush_buyback()` subject to all sandwich guards (`<= 0.50%` XLM reserve cap,
//!   `>= 10m` cooldown, `min_strn_out >= expected_from_30m_twap * 0.98`).
//!   Also exposes permissionless `flush_buyback()` for UI callers.
//! - Incoming STRN: `50%` Saturn Foundation / `50%` STRN `StakingPool` (plain SEP-41 push).

use saturn_math::{
    compute_holder_discount_pct, mul_div_floor, BUYBACK_MAX_RESERVE_BPS,
    FEE_ROUTER_FLUSH_COOLDOWN_SECS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, SCALE_18,
    TWAP_SLIPPAGE_BPS,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, BytesN,
    Env, IntoVal, Symbol, Val,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum RouterError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidAmount = 3,
    InsufficientBalance = 4,
    BuybackNotConfigured = 5,
    CooldownActive = 6,
    BufferEmpty = 7,
    PoolUnavailable = 8,
    TwapUnavailable = 9,
    TwapSlippageExceeded = 10,
    Unauthorized = 11,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RouterConfig {
    pub governance: Address,
    pub foundation: Address,
    pub xlm_token: Address,
    pub saturn_amm: Address,
    pub black_hole: Address,
    pub strn_token: Option<Address>,
    pub strn_staking_pool: Option<Address>,
    pub xlm_registry: Option<Address>,
    /// Optional Governance-timelocked toggle (defaults to `false` = 100% Buy & BlackHole).
    pub route_20pct_to_stakers: bool,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    BuybackXlmBuffer,
    LastFlushTs,
    TotalXlmRouted,
    TotalStrnRouted,
    TotalStrnBoughtBack,
}

fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
}

#[contract]
pub struct FeeRouter;

#[contractimpl]
impl FeeRouter {
    pub fn initialize(
        env: Env,
        governance: Address,
        foundation: Address,
        xlm_token: Address,
        saturn_amm: Address,
        black_hole: Address,
    ) -> Result<(), RouterError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(RouterError::AlreadyInitialized);
        }
        let cfg = RouterConfig {
            governance,
            foundation,
            xlm_token,
            saturn_amm,
            black_hole,
            strn_token: None,
            strn_staking_pool: None,
            xlm_registry: None,
            route_20pct_to_stakers: false,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        env.storage()
            .instance()
            .set(&DataKey::BuybackXlmBuffer, &0i128);
        env.storage().instance().set(&DataKey::LastFlushTs, &0u64);
        env.storage()
            .instance()
            .set(&DataKey::TotalXlmRouted, &0i128);
        env.storage()
            .instance()
            .set(&DataKey::TotalStrnRouted, &0i128);
        env.storage()
            .instance()
            .set(&DataKey::TotalStrnBoughtBack, &0i128);
        bump_instance(&env);
        Ok(())
    }

    /// Configures STRN token & STRN StakingPool (callable by Governance or Foundation admin during bootstrap).
    pub fn set_strn_addresses(
        env: Env,
        caller: Address,
        strn_token: Address,
        strn_staking_pool: Address,
    ) -> Result<(), RouterError> {
        caller.require_auth();
        bump_instance(&env);
        let mut cfg = Self::load_config(&env)?;
        if caller != cfg.governance && caller != cfg.foundation {
            return Err(RouterError::Unauthorized);
        }
        cfg.strn_token = Some(strn_token);
        cfg.strn_staking_pool = Some(strn_staking_pool);
        env.storage().instance().set(&DataKey::Config, &cfg);
        Ok(())
    }

    /// Configures `.xlm` Registry for live bidirectional `+5%` fee discount checks.
    pub fn set_xlm_registry(
        env: Env,
        caller: Address,
        xlm_registry: Address,
    ) -> Result<(), RouterError> {
        caller.require_auth();
        bump_instance(&env);
        let mut cfg = Self::load_config(&env)?;
        if caller != cfg.governance && caller != cfg.foundation {
            return Err(RouterError::Unauthorized);
        }
        cfg.xlm_registry = Some(xlm_registry);
        env.storage().instance().set(&DataKey::Config, &cfg);
        Ok(())
    }

    /// Governance-only toggle for optional `20%` XLM share routing (`0` = BlackHole, `1` = STRN StakingPool).
    pub fn set_route_20pct_to_stakers(env: Env, flag: i128) -> Result<(), RouterError> {
        bump_instance(&env);
        let mut cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        cfg.route_20pct_to_stakers = flag != 0;
        env.storage().instance().set(&DataKey::Config, &cfg);
        Ok(())
    }

    /// Timelocked upgrade entrypoint restricted strictly to `Governance`.
    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), RouterError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    /// Routes already-transferred XLM (`80%` Foundation, `20%` queued into `buyback_xlm_buffer`).
    ///
    /// - `SaturnAMM` MUST pass `allow_auto_flush = false` (guaranteeing zero re-entrancy).
    /// - Non-`SaturnAMM` contracts pass `allow_auto_flush = true` to opportunistically flush
    ///   queued buybacks on-chain without any off-chain keeper bot.
    pub fn route_xlm(env: Env, amount: i128, allow_auto_flush: bool) -> Result<(), RouterError> {
        bump_instance(&env);
        if amount <= 0 {
            return Err(RouterError::InvalidAmount);
        }
        let cfg = Self::load_config(&env)?;
        let self_addr = env.current_contract_address();
        let xlm = token::Client::new(&env, &cfg.xlm_token);

        let cur_buffer: i128 = env
            .storage()
            .instance()
            .get(&DataKey::BuybackXlmBuffer)
            .unwrap_or(0);
        let avail = xlm.balance(&self_addr) - cur_buffer;
        if avail < amount {
            return Err(RouterError::InsufficientBalance);
        }

        let foundation_share = mul_div_floor(amount, 80, 100);
        let buyback_share = amount - foundation_share;

        if foundation_share > 0 {
            xlm.transfer(&self_addr, &cfg.foundation, &foundation_share);
        }
        let new_buffer = cur_buffer + buyback_share;
        env.storage()
            .instance()
            .set(&DataKey::BuybackXlmBuffer, &new_buffer);

        let total: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalXlmRouted)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::TotalXlmRouted, &(total + amount));

        env.events().publish(
            (symbol_short!("router"), symbol_short!("xlm")),
            (amount, foundation_share, buyback_share),
        );

        // Opportunistic self-driving buyback flush for non-AMM callers (never reverts outer tx).
        if allow_auto_flush {
            let _ = Self::try_flush_inner(&env, &cfg, true);
        }

        Ok(())
    }

    /// 1-click sweep helper for `G_COLLECTOR` (or any authorized caller) to pull XLM and route `80/20`.
    pub fn sweep_collector_xlm(env: Env, from: Address, amount: i128) -> Result<(), RouterError> {
        from.require_auth();
        bump_instance(&env);
        if amount <= 0 {
            return Err(RouterError::InvalidAmount);
        }
        let cfg = Self::load_config(&env)?;
        let xlm = token::Client::new(&env, &cfg.xlm_token);
        xlm.transfer(&from, &env.current_contract_address(), &amount);
        Self::route_xlm(env, amount, true)
    }

    /// Routes already-transferred `STRN` (`50%` Saturn Foundation / `50%` `STRN` `StakingPool`).
    pub fn route_strn(env: Env, amount: i128) -> Result<(), RouterError> {
        bump_instance(&env);
        if amount <= 0 {
            return Err(RouterError::InvalidAmount);
        }
        let cfg = Self::load_config(&env)?;
        let strn_addr = cfg
            .strn_token
            .clone()
            .ok_or(RouterError::BuybackNotConfigured)?;
        let staking_addr = cfg
            .strn_staking_pool
            .clone()
            .ok_or(RouterError::BuybackNotConfigured)?;

        let self_addr = env.current_contract_address();
        let strn = token::Client::new(&env, &strn_addr);
        if strn.balance(&self_addr) < amount {
            return Err(RouterError::InsufficientBalance);
        }

        let foundation_share = amount / 2;
        let staking_share = amount - foundation_share;

        if foundation_share > 0 {
            strn.transfer(&self_addr, &cfg.foundation, &foundation_share);
        }
        if staking_share > 0 {
            // Plain SEP-41 push (strictly acyclic — never invokes StakingPool).
            strn.transfer(&self_addr, &staking_addr, &staking_share);
        }

        let total: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalStrnRouted)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::TotalStrnRouted, &(total + amount));

        env.events().publish(
            (symbol_short!("router"), symbol_short!("strn")),
            (amount, foundation_share, staking_share),
        );
        Ok(())
    }

    /// Permissionless TWAP-guarded buyback flush:
    /// - Cooldown: `>= 10m` (`600s`)
    /// - Cap: `<= 0.50%` of `STRN/XLM` pool XLM reserve per flush
    /// - Slippage: `min_strn_out >= expected_from_30m_twap * 0.98`
    /// - Destination: `BlackHole` (or `STRN` `StakingPool` if Governance toggled `route_20pct_to_stakers`)
    pub fn flush_buyback(env: Env) -> Result<i128, RouterError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        Self::try_flush_inner(&env, &cfg, false)
    }

    /// Computes ONLY the `STRN` `SP` discount tier (`0/10/20/30`) without calling `XLMRegistry`
    /// (used by `XLMRegistry` itself to stay 100% acyclic in the Soroban VM).
    pub fn get_sp_discount_pct(env: Env, user: Address) -> u32 {
        bump_instance(&env);
        let cfg = match env
            .storage()
            .instance()
            .get::<DataKey, RouterConfig>(&DataKey::Config)
        {
            Some(c) => c,
            None => return 0,
        };
        let warmed_sp: i128 = match &cfg.strn_staking_pool {
            Some(pool) => {
                let args: soroban_sdk::Vec<Val> = vec![&env, user.into_val(&env)];
                env.invoke_contract(pool, &Symbol::new(&env, "warmed_sp"), args)
            }
            None => 0,
        };
        compute_holder_discount_pct(warmed_sp, false)
    }

    /// Computes live holder discount percentage (`0..=35`) from utility-warmed `STRN` `SP`
    /// (`>= 72h` lot age) and live bidirectional `.xlm` primary domain ownership.
    pub fn get_discount_pct(env: Env, user: Address) -> u32 {
        bump_instance(&env);
        let cfg = match env.storage().instance().get::<DataKey, RouterConfig>(&DataKey::Config) {
            Some(c) => c,
            None => return 0,
        };
        let warmed_sp: i128 = match &cfg.strn_staking_pool {
            Some(pool) => {
                let args: soroban_sdk::Vec<Val> = vec![&env, user.clone().into_val(&env)];
                env.invoke_contract(pool, &Symbol::new(&env, "warmed_sp"), args)
            }
            None => 0,
        };
        let has_xlm: bool = match &cfg.xlm_registry {
            Some(reg) => {
                let args: soroban_sdk::Vec<Val> = vec![&env, user.into_val(&env)];
                env.invoke_contract(reg, &Symbol::new(&env, "has_active_primary"), args)
            }
            None => false,
        };
        compute_holder_discount_pct(warmed_sp, has_xlm)
    }

    // ------------------------------------------------------------------------
    // Read-Only Getters
    // ------------------------------------------------------------------------

    pub fn get_config(env: Env) -> Result<RouterConfig, RouterError> {
        bump_instance(&env);
        Self::load_config(&env)
    }

    pub fn get_buyback_buffer(env: Env) -> i128 {
        bump_instance(&env);
        env.storage()
            .instance()
            .get(&DataKey::BuybackXlmBuffer)
            .unwrap_or(0)
    }

    pub fn get_last_flush_ts(env: Env) -> u64 {
        bump_instance(&env);
        env.storage()
            .instance()
            .get(&DataKey::LastFlushTs)
            .unwrap_or(0)
    }

    pub fn get_totals(env: Env) -> (i128, i128, i128) {
        bump_instance(&env);
        let xlm = env
            .storage()
            .instance()
            .get(&DataKey::TotalXlmRouted)
            .unwrap_or(0);
        let strn = env
            .storage()
            .instance()
            .get(&DataKey::TotalStrnRouted)
            .unwrap_or(0);
        let bought = env
            .storage()
            .instance()
            .get(&DataKey::TotalStrnBoughtBack)
            .unwrap_or(0);
        (xlm, strn, bought)
    }

    // ------------------------------------------------------------------------
    // Internal Buyback Execution
    // ------------------------------------------------------------------------

    fn load_config(env: &Env) -> Result<RouterConfig, RouterError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(RouterError::NotInitialized)
    }

    fn try_flush_inner(
        env: &Env,
        cfg: &RouterConfig,
        opportunistic: bool,
    ) -> Result<i128, RouterError> {
        let buffer: i128 = env
            .storage()
            .instance()
            .get(&DataKey::BuybackXlmBuffer)
            .unwrap_or(0);
        if buffer <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::BufferEmpty)
            };
        }

        let strn_addr = match &cfg.strn_token {
            Some(a) => a.clone(),
            None => {
                return if opportunistic {
                    Ok(0)
                } else {
                    Err(RouterError::BuybackNotConfigured)
                }
            }
        };

        let now = env.ledger().timestamp();
        let last_flush: u64 = env
            .storage()
            .instance()
            .get(&DataKey::LastFlushTs)
            .unwrap_or(0);
        if last_flush > 0 && now < last_flush.saturating_add(FEE_ROUTER_FLUSH_COOLDOWN_SECS) {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::CooldownActive)
            };
        }

        // Query STRN/XLM reserves from SaturnAMM
        let res_args: soroban_sdk::Vec<Val> = vec![env, strn_addr.clone().into_val(env)];
        let (xlm_res, tok_res): (i128, i128) = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "get_reserves"),
            res_args,
        );
        if xlm_res <= 0 || tok_res <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::PoolUnavailable)
            };
        }

        // Cap per flush to <= 0.50% of STRN/XLM XLM reserve
        let max_spend = mul_div_floor(xlm_res, BUYBACK_MAX_RESERVE_BPS, 10_000);
        if max_spend <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::PoolUnavailable)
            };
        }
        let xlm_to_spend = buffer.min(max_spend);

        // Query 30m TWAP price (XLM per STRN scaled by 10^18)
        let twap_args: soroban_sdk::Vec<Val> = vec![env, strn_addr.clone().into_val(env)];
        let twap_price_18: i128 = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "get_twap_30m"),
            twap_args,
        );
        if twap_price_18 <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::TwapUnavailable)
            };
        }

        // min_strn_out >= expected_from_30m_twap * 0.98
        let expected_strn = mul_div_floor(xlm_to_spend, SCALE_18, twap_price_18);
        let min_strn_out = mul_div_floor(expected_strn, 10_000 - TWAP_SLIPPAGE_BPS, 10_000);
        if min_strn_out <= 0 {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::TwapSlippageExceeded)
            };
        }

        // Pre-quote swap output to avoid reverting opportunistic flushes during volatile/manipulated ledgers
        let quote_args: soroban_sdk::Vec<Val> = vec![
            env,
            strn_addr.clone().into_val(env),
            true.into_val(env), // buy_token (XLM -> STRN)
            xlm_to_spend.into_val(env),
            0u32.into_val(env), // internal caller => 0% discount
        ];
        let quoted_out: i128 = env.invoke_contract(
            &cfg.saturn_amm,
            &Symbol::new(env, "quote_swap"),
            quote_args,
        );
        if quoted_out < min_strn_out {
            return if opportunistic {
                Ok(0)
            } else {
                Err(RouterError::TwapSlippageExceeded)
            };
        }

        // Determine destination: BlackHole (default) or STRN StakingPool (if Governance toggled)
        let recipient = if cfg.route_20pct_to_stakers {
            cfg.strn_staking_pool
                .clone()
                .unwrap_or_else(|| cfg.black_hole.clone())
        } else {
            cfg.black_hole.clone()
        };

        // Update state BEFORE invoking SaturnAMM (checks-effects-interactions)
        env.storage()
            .instance()
            .set(&DataKey::BuybackXlmBuffer, &(buffer - xlm_to_spend));
        env.storage().instance().set(&DataKey::LastFlushTs, &now);

        // Execute swap via SaturnAMM (caller = FeeRouter => SaturnAMM skips discount lookup and passes allow_auto_flush = false)
        let self_addr = env.current_contract_address();
        let xlm = token::Client::new(env, &cfg.xlm_token);
        xlm.transfer(&self_addr, &cfg.saturn_amm, &xlm_to_spend);

        let swap_args: soroban_sdk::Vec<Val> = vec![
            env,
            self_addr.into_val(env),
            strn_addr.into_val(env),
            true.into_val(env), // xlm_to_token
            xlm_to_spend.into_val(env),
            min_strn_out.into_val(env),
            recipient.clone().into_val(env),
            true.into_val(env), // pre_funded = true
        ];
        let strn_out: i128 =
            env.invoke_contract(&cfg.saturn_amm, &Symbol::new(env, "swap"), swap_args);

        let total_bought: i128 = env
            .storage()
            .instance()
            .get(&DataKey::TotalStrnBoughtBack)
            .unwrap_or(0);
        env.storage()
            .instance()
            .set(&DataKey::TotalStrnBoughtBack, &(total_bought + strn_out));

        env.events().publish(
            (symbol_short!("router"), symbol_short!("buyback")),
            (xlm_to_spend, strn_out, recipient),
        );
        Ok(strn_out)
    }
}
