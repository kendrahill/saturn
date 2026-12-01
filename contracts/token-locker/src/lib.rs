#![no_std]

//! Saturn TokenLocker — 100% Immutable, Non-Upgradable Token & Graduated LP Vault.
//!
//! By design, this contract contains ZERO `upgrade()` entrypoint (matching `BlackHole`),
//! making graduated LP locks and permanent locks cryptographically irreversible.
//!
//! Fee schedule:
//! - Launchpad graduation LP lock: `0 XLM` (when invoked by `launchpad_factory`)
//! - General SEP-41 / LP locks: `25 XLM` (minus eligible holder discount) -> `FeeRouter`

use saturn_math::{
    mul_div_floor, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, PERSISTENT_BUMP_AMOUNT,
    PERSISTENT_LIFETIME_THRESHOLD, TOKEN_LOCKER_FEE_XLM,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, Env,
    IntoVal, Symbol, Val,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum LockerError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidAmount = 3,
    InvalidSchedule = 4,
    LockNotFound = 5,
    PermanentLock = 6,
    CliffNotReached = 7,
    NothingToWithdraw = 8,
    Unauthorized = 9,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenLock {
    pub id: u64,
    pub creator: Address,
    pub beneficiary: Address,
    /// For SEP-41 locks: the SEP-41 token address. For AMM LP locks: the pool's token address.
    pub token: Address,
    /// `Some(amm_addr)` if this lock holds SaturnAMM LP shares; `None` for standard SEP-41 tokens.
    pub amm_contract: Option<Address>,
    pub total_amount: i128,
    pub withdrawn_amount: i128,
    pub start_time: u64,
    pub cliff_time: u64,
    pub end_time: u64,
    pub is_permanent: bool,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    XlmToken,
    FeeRouter,
    LaunchpadFactory,
    NextLockId,
    Lock(u64),
}

fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(INSTANCE_LIFETIME_THRESHOLD, INSTANCE_BUMP_AMOUNT);
}

fn bump_persistent(env: &Env, key: &DataKey) {
    env.storage()
        .persistent()
        .extend_ttl(key, PERSISTENT_LIFETIME_THRESHOLD, PERSISTENT_BUMP_AMOUNT);
}

fn query_discount_pct(env: &Env, fee_router: &Address, user: &Address) -> u32 {
    let args: soroban_sdk::Vec<Val> = vec![env, user.clone().into_val(env)];
    env.invoke_contract::<u32>(fee_router, &Symbol::new(env, "get_discount_pct"), args)
}

fn route_fee_to_router(env: &Env, xlm_token: &Address, fee_router: &Address, payer: &Address) {
    let disc = query_discount_pct(env, fee_router, payer);
    let fee_xlm = mul_div_floor(TOKEN_LOCKER_FEE_XLM, (100 - disc.min(35)) as i128, 100);
    if fee_xlm > 0 {
        let xlm = token::Client::new(env, xlm_token);
        xlm.transfer(payer, fee_router, &fee_xlm);
        // Non-SaturnAMM caller => allow opportunistic self-driving TWAP buyback flush
        let args: soroban_sdk::Vec<Val> = vec![env, fee_xlm.into_val(env), true.into_val(env)];
        env.invoke_contract::<Val>(fee_router, &Symbol::new(env, "route_xlm"), args);
    }
}

#[contract]
pub struct TokenLocker;

#[contractimpl]
impl TokenLocker {
    /// One-time initialization. Cannot be re-initialized or upgraded.
    pub fn initialize(
        env: Env,
        xlm_token: Address,
        fee_router: Address,
        launchpad_factory: Address,
    ) -> Result<(), LockerError> {
        if env.storage().instance().has(&DataKey::XlmToken) {
            return Err(LockerError::AlreadyInitialized);
        }
        env.storage().instance().set(&DataKey::XlmToken, &xlm_token);
        env.storage()
            .instance()
            .set(&DataKey::FeeRouter, &fee_router);
        env.storage()
            .instance()
            .set(&DataKey::LaunchpadFactory, &launchpad_factory);
        env.storage().instance().set(&DataKey::NextLockId, &1u64);
        bump_instance(&env);
        Ok(())
    }

    pub fn is_immutable(env: Env) -> bool {
        bump_instance(&env);
        true
    }

    /// Creates a cliff/linear (or permanent) SEP-41 token lock.
    /// Charges `25 XLM` (minus holder discount) routed to `FeeRouter`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_lock(
        env: Env,
        creator: Address,
        beneficiary: Address,
        token_addr: Address,
        amount: i128,
        cliff_time: u64,
        end_time: u64,
        is_permanent: bool,
    ) -> Result<u64, LockerError> {
        creator.require_auth();
        bump_instance(&env);

        if amount <= 0 {
            return Err(LockerError::InvalidAmount);
        }
        let now = env.ledger().timestamp();
        if !is_permanent && (end_time < cliff_time || end_time <= now) {
            return Err(LockerError::InvalidSchedule);
        }

        let xlm_token: Address = env
            .storage()
            .instance()
            .get(&DataKey::XlmToken)
            .ok_or(LockerError::NotInitialized)?;
        let fee_router: Address = env
            .storage()
            .instance()
            .get(&DataKey::FeeRouter)
            .ok_or(LockerError::NotInitialized)?;

        // Collect 25 XLM lock fee -> FeeRouter
        route_fee_to_router(&env, &xlm_token, &fee_router, &creator);

        // Pull locked SEP-41 tokens into this immutable vault
        let tok = token::Client::new(&env, &token_addr);
        tok.transfer(&creator, &env.current_contract_address(), &amount);

        let lock_id = Self::store_lock(
            &env,
            TokenLock {
                id: 0,
                creator: creator.clone(),
                beneficiary: beneficiary.clone(),
                token: token_addr.clone(),
                amm_contract: None,
                total_amount: amount,
                withdrawn_amount: 0,
                start_time: now,
                cliff_time: if is_permanent { u64::MAX } else { cliff_time },
                end_time: if is_permanent { u64::MAX } else { end_time },
                is_permanent,
            },
        );

        env.events().publish(
            (symbol_short!("locker"), symbol_short!("created")),
            (lock_id, token_addr, beneficiary, amount, is_permanent),
        );
        Ok(lock_id)
    }

    /// Permanently locks `SaturnAMM` LP shares inside this non-upgradable vault.
    /// `0 XLM` fee for `launchpad_factory` graduation LP locks; `25 XLM` for general users.
    pub fn lock_amm_lp_permanent(
        env: Env,
        from: Address,
        amm_contract: Address,
        pool_token: Address,
        lp_amount: i128,
    ) -> Result<u64, LockerError> {
        from.require_auth();
        bump_instance(&env);

        if lp_amount <= 0 {
            return Err(LockerError::InvalidAmount);
        }

        let factory: Address = env
            .storage()
            .instance()
            .get(&DataKey::LaunchpadFactory)
            .ok_or(LockerError::NotInitialized)?;

        if from != factory {
            let xlm_token: Address = env
                .storage()
                .instance()
                .get(&DataKey::XlmToken)
                .ok_or(LockerError::NotInitialized)?;
            let fee_router: Address = env
                .storage()
                .instance()
                .get(&DataKey::FeeRouter)
                .ok_or(LockerError::NotInitialized)?;
            route_fee_to_router(&env, &xlm_token, &fee_router, &from);
        }

        // Verify AMM LP shares have been transferred to TokenLocker (or pull via transfer_lp).
        // Caller either transferred LP to TokenLocker right before calling or authorizes transfer_lp.
        let lp_bal_args: soroban_sdk::Vec<Val> = vec![
            &env,
            pool_token.clone().into_val(&env),
            env.current_contract_address().into_val(&env),
        ];
        let current_lp: i128 =
            env.invoke_contract(&amm_contract, &Symbol::new(&env, "lp_balance"), lp_bal_args);
        if current_lp < lp_amount {
            let xfer_args: soroban_sdk::Vec<Val> = vec![
                &env,
                pool_token.clone().into_val(&env),
                from.clone().into_val(&env),
                env.current_contract_address().into_val(&env),
                lp_amount.into_val(&env),
            ];
            env.invoke_contract::<Val>(&amm_contract, &Symbol::new(&env, "transfer_lp"), xfer_args);
        }

        let now = env.ledger().timestamp();
        let lock_id = Self::store_lock(
            &env,
            TokenLock {
                id: 0,
                creator: from.clone(),
                beneficiary: env.current_contract_address(),
                token: pool_token.clone(),
                amm_contract: Some(amm_contract),
                total_amount: lp_amount,
                withdrawn_amount: 0,
                start_time: now,
                cliff_time: u64::MAX,
                end_time: u64::MAX,
                is_permanent: true,
            },
        );

        env.events().publish(
            (symbol_short!("locker"), symbol_short!("lp_lock")),
            (lock_id, pool_token, lp_amount),
        );
        Ok(lock_id)
    }

    /// Withdraws currently vested SEP-41 tokens from a non-permanent lock.
    pub fn withdraw(env: Env, lock_id: u64) -> Result<i128, LockerError> {
        bump_instance(&env);
        let key = DataKey::Lock(lock_id);
        let mut lock: TokenLock = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(LockerError::LockNotFound)?;

        if lock.is_permanent || lock.amm_contract.is_some() {
            return Err(LockerError::PermanentLock);
        }
        lock.beneficiary.require_auth();

        let now = env.ledger().timestamp();
        if now < lock.cliff_time {
            return Err(LockerError::CliffNotReached);
        }

        let claim = Self::compute_claimable(&lock, now);
        if claim <= 0 {
            return Err(LockerError::NothingToWithdraw);
        }

        lock.withdrawn_amount += claim;
        env.storage().persistent().set(&key, &lock);
        bump_persistent(&env, &key);

        let tok = token::Client::new(&env, &lock.token);
        tok.transfer(&env.current_contract_address(), &lock.beneficiary, &claim);

        env.events().publish(
            (symbol_short!("locker"), symbol_short!("withdraw")),
            (lock_id, lock.beneficiary, claim),
        );
        Ok(claim)
    }

    pub fn transfer_beneficiary(
        env: Env,
        lock_id: u64,
        new_beneficiary: Address,
    ) -> Result<(), LockerError> {
        bump_instance(&env);
        let key = DataKey::Lock(lock_id);
        let mut lock: TokenLock = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(LockerError::LockNotFound)?;
        if lock.is_permanent {
            return Err(LockerError::PermanentLock);
        }
        lock.beneficiary.require_auth();
        lock.beneficiary = new_beneficiary.clone();
        env.storage().persistent().set(&key, &lock);
        bump_persistent(&env, &key);
        Ok(())
    }

    pub fn get_lock(env: Env, lock_id: u64) -> Option<TokenLock> {
        let key = DataKey::Lock(lock_id);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn claimable(env: Env, lock_id: u64) -> i128 {
        let key = DataKey::Lock(lock_id);
        match env.storage().persistent().get::<DataKey, TokenLock>(&key) {
            Some(lock) => Self::compute_claimable(&lock, env.ledger().timestamp()),
            None => 0,
        }
    }

    pub fn lock_count(env: Env) -> u64 {
        bump_instance(&env);
        env.storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::NextLockId)
            .unwrap_or(1)
            .saturating_sub(1)
    }

    fn compute_claimable(lock: &TokenLock, now: u64) -> i128 {
        if lock.is_permanent || now < lock.cliff_time {
            return 0;
        }
        let vested = if now >= lock.end_time || lock.end_time <= lock.start_time {
            lock.total_amount
        } else {
            let elapsed = (now - lock.start_time) as i128;
            let duration = (lock.end_time - lock.start_time) as i128;
            mul_div_floor(lock.total_amount, elapsed, duration)
        };
        vested.saturating_sub(lock.withdrawn_amount)
    }

    fn store_lock(env: &Env, mut lock: TokenLock) -> u64 {
        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextLockId)
            .unwrap_or(1);
        lock.id = id;
        let key = DataKey::Lock(id);
        env.storage().persistent().set(&key, &lock);
        bump_persistent(env, &key);
        env.storage()
            .instance()
            .set(&DataKey::NextLockId, &(id + 1));
        id
    }
}
