#![no_std]

//! Saturn Protocol Timelocked Governance Contract.
//!
//! - Owned by `admin: Address` (Saturn Foundation; Stellar multi-sig compatible).
//! - Two-step admin transfer (`propose_admin` -> `accept_admin`).
//! - Mandatory `48h–72h` (`172_800s..=259_200s`) on-chain timelock for WASM upgrades,
//!   oracle changes, and protocol fee updates.
//! - Hardcoded protocol fee ceilings enforced at both queue and execution time:
//!   - Curve fee `<= 200 bps`
//!   - AMM max fee `<= 100 bps`
//!   - Secondary marketplace fee `<= 500 bps`

use saturn_math::{
    INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, MAX_AMM_FEE_BPS, MAX_CURVE_FEE_BPS,
    MAX_MARKETPLACE_FEE_BPS, MAX_TIMELOCK_SECS, MIN_TIMELOCK_SECS, PERSISTENT_BUMP_AMOUNT,
    PERSISTENT_LIFETIME_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, vec, Address, BytesN, Env,
    IntoVal, Symbol, Val,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum GovError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidTimelock = 3,
    FeeCeilingExceeded = 4,
    NoPendingAdmin = 5,
    ActionNotFound = 6,
    ActionAlreadyExecuted = 7,
    ActionCancelled = 8,
    TimelockNotElapsed = 9,
    InvalidParam = 10,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ActionKind {
    Upgrade(Address, BytesN<32>),
    SetParamI128(Symbol, i128),
    SetParamAddr(Symbol, Address),
    SetTimelockDelay(u64),
    CallTarget(Address, Symbol, i128),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TimelockAction {
    pub id: u64,
    pub kind: ActionKind,
    pub queued_at: u64,
    pub execute_after: u64,
    pub executed: bool,
    pub cancelled: bool,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    PendingAdmin,
    TimelockDelay,
    NextActionId,
    Action(u64),
    ParamI128(Symbol),
    ParamAddr(Symbol),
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

fn validate_param_i128(env: &Env, param: &Symbol, value: i128) -> Result<(), GovError> {
    if value < 0 {
        return Err(GovError::InvalidParam);
    }
    if *param == Symbol::new(env, "curve_fee_bps") && value > MAX_CURVE_FEE_BPS as i128 {
        return Err(GovError::FeeCeilingExceeded);
    }
    if *param == Symbol::new(env, "amm_max_fee_bps") && value > MAX_AMM_FEE_BPS as i128 {
        return Err(GovError::FeeCeilingExceeded);
    }
    if *param == Symbol::new(env, "market_fee_bps") && value > MAX_MARKETPLACE_FEE_BPS as i128 {
        return Err(GovError::FeeCeilingExceeded);
    }
    Ok(())
}

#[contract]
pub struct Governance;

#[contractimpl]
impl Governance {
    /// Initializes Governance with `admin` and `timelock_delay` in `[48h, 72h]`.
    pub fn initialize(env: Env, admin: Address, timelock_delay: u64) -> Result<(), GovError> {
        if env.storage().instance().has(&DataKey::Admin) {
            return Err(GovError::AlreadyInitialized);
        }
        if !(MIN_TIMELOCK_SECS..=MAX_TIMELOCK_SECS).contains(&timelock_delay) {
            return Err(GovError::InvalidTimelock);
        }
        env.storage().instance().set(&DataKey::Admin, &admin);
        env.storage()
            .instance()
            .set(&DataKey::TimelockDelay, &timelock_delay);
        env.storage().instance().set(&DataKey::NextActionId, &1u64);
        bump_instance(&env);

        env.events().publish(
            (symbol_short!("gov"), symbol_short!("init")),
            (admin, timelock_delay),
        );
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Two-Step Admin Transfer
    // ------------------------------------------------------------------------

    pub fn propose_admin(env: Env, new_admin: Address) -> Result<(), GovError> {
        let admin = Self::require_admin(&env)?;
        bump_instance(&env);
        env.storage()
            .instance()
            .set(&DataKey::PendingAdmin, &new_admin);
        env.events().publish(
            (symbol_short!("gov"), symbol_short!("prop_adm")),
            (admin, new_admin),
        );
        Ok(())
    }

    pub fn cancel_proposed_admin(env: Env) -> Result<(), GovError> {
        Self::require_admin(&env)?;
        bump_instance(&env);
        env.storage().instance().remove(&DataKey::PendingAdmin);
        env.events()
            .publish((symbol_short!("gov"), symbol_short!("canc_adm")), ());
        Ok(())
    }

    pub fn accept_admin(env: Env) -> Result<(), GovError> {
        bump_instance(&env);
        let pending: Address = env
            .storage()
            .instance()
            .get(&DataKey::PendingAdmin)
            .ok_or(GovError::NoPendingAdmin)?;
        pending.require_auth();
        env.storage().instance().set(&DataKey::Admin, &pending);
        env.storage().instance().remove(&DataKey::PendingAdmin);
        env.events()
            .publish((symbol_short!("gov"), symbol_short!("acc_adm")), pending);
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Timelock Queueing & Execution (48h–72h Mandatory Delay)
    // ------------------------------------------------------------------------

    pub fn queue_upgrade(
        env: Env,
        target: Address,
        new_wasm_hash: BytesN<32>,
    ) -> Result<u64, GovError> {
        Self::require_admin(&env)?;
        Self::queue_inner(&env, ActionKind::Upgrade(target, new_wasm_hash))
    }

    pub fn queue_param_i128(env: Env, param: Symbol, value: i128) -> Result<u64, GovError> {
        Self::require_admin(&env)?;
        validate_param_i128(&env, &param, value)?;
        Self::queue_inner(&env, ActionKind::SetParamI128(param, value))
    }

    pub fn queue_param_addr(env: Env, param: Symbol, addr: Address) -> Result<u64, GovError> {
        Self::require_admin(&env)?;
        Self::queue_inner(&env, ActionKind::SetParamAddr(param, addr))
    }

    pub fn queue_timelock_delay(env: Env, new_delay: u64) -> Result<u64, GovError> {
        Self::require_admin(&env)?;
        if !(MIN_TIMELOCK_SECS..=MAX_TIMELOCK_SECS).contains(&new_delay) {
            return Err(GovError::InvalidTimelock);
        }
        Self::queue_inner(&env, ActionKind::SetTimelockDelay(new_delay))
    }

    pub fn queue_target_call(
        env: Env,
        target: Address,
        fn_name: Symbol,
        arg_i128: i128,
    ) -> Result<u64, GovError> {
        Self::require_admin(&env)?;
        Self::queue_inner(&env, ActionKind::CallTarget(target, fn_name, arg_i128))
    }

    pub fn cancel_action(env: Env, action_id: u64) -> Result<(), GovError> {
        Self::require_admin(&env)?;
        bump_instance(&env);
        let key = DataKey::Action(action_id);
        let mut action: TimelockAction = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(GovError::ActionNotFound)?;
        if action.executed {
            return Err(GovError::ActionAlreadyExecuted);
        }
        action.cancelled = true;
        env.storage().persistent().set(&key, &action);
        bump_persistent(&env, &key);
        env.events()
            .publish((symbol_short!("gov"), symbol_short!("cancel")), action_id);
        Ok(())
    }

    /// Executes a queued timelock action once `now >= execute_after`.
    /// Emits diagnostic events and invokes target upgrade / parameter updates.
    pub fn execute_action(env: Env, action_id: u64) -> Result<(), GovError> {
        Self::require_admin(&env)?;
        bump_instance(&env);

        let key = DataKey::Action(action_id);
        let mut action: TimelockAction = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(GovError::ActionNotFound)?;
        if action.executed {
            return Err(GovError::ActionAlreadyExecuted);
        }
        if action.cancelled {
            return Err(GovError::ActionCancelled);
        }
        let now = env.ledger().timestamp();
        if now < action.execute_after {
            return Err(GovError::TimelockNotElapsed);
        }

        // Re-verify invariants before marking executed & mutating state.
        match &action.kind {
            ActionKind::SetParamI128(param, val) => validate_param_i128(&env, param, *val)?,
            ActionKind::SetTimelockDelay(delay) => {
                if !(MIN_TIMELOCK_SECS..=MAX_TIMELOCK_SECS).contains(delay) {
                    return Err(GovError::InvalidTimelock);
                }
            }
            _ => {}
        }

        action.executed = true;
        env.storage().persistent().set(&key, &action);
        bump_persistent(&env, &key);

        match action.kind.clone() {
            ActionKind::Upgrade(target, wasm_hash) => {
                if target == env.current_contract_address() {
                    env.deployer().update_current_contract_wasm(wasm_hash.clone());
                } else {
                    let args: soroban_sdk::Vec<Val> = vec![&env, wasm_hash.clone().into_val(&env)];
                    env.invoke_contract::<Val>(&target, &symbol_short!("upgrade"), args);
                }
                env.events().publish(
                    (symbol_short!("gov"), symbol_short!("exec_upg")),
                    (action_id, target, wasm_hash),
                );
            }
            ActionKind::SetParamI128(param, val) => {
                let pkey = DataKey::ParamI128(param.clone());
                env.storage().persistent().set(&pkey, &val);
                bump_persistent(&env, &pkey);
                env.events().publish(
                    (symbol_short!("gov"), symbol_short!("exec_prm")),
                    (action_id, param, val),
                );
            }
            ActionKind::SetParamAddr(param, addr) => {
                let pkey = DataKey::ParamAddr(param.clone());
                env.storage().persistent().set(&pkey, &addr);
                bump_persistent(&env, &pkey);
                env.events().publish(
                    (symbol_short!("gov"), symbol_short!("exec_adr")),
                    (action_id, param, addr),
                );
            }
            ActionKind::SetTimelockDelay(delay) => {
                env.storage()
                    .instance()
                    .set(&DataKey::TimelockDelay, &delay);
                env.events().publish(
                    (symbol_short!("gov"), symbol_short!("exec_dly")),
                    (action_id, delay),
                );
            }
            ActionKind::CallTarget(target, fn_name, arg_i128) => {
                let args: soroban_sdk::Vec<Val> = vec![&env, arg_i128.into_val(&env)];
                env.invoke_contract::<Val>(&target, &fn_name, args);
                env.events().publish(
                    (symbol_short!("gov"), symbol_short!("exec_cal")),
                    (action_id, target, fn_name, arg_i128),
                );
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Read-Only Getters
    // ------------------------------------------------------------------------

    pub fn get_admin(env: Env) -> Result<Address, GovError> {
        bump_instance(&env);
        env.storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(GovError::NotInitialized)
    }

    pub fn get_pending_admin(env: Env) -> Option<Address> {
        bump_instance(&env);
        env.storage().instance().get(&DataKey::PendingAdmin)
    }

    pub fn get_timelock_delay(env: Env) -> u64 {
        bump_instance(&env);
        env.storage()
            .instance()
            .get(&DataKey::TimelockDelay)
            .unwrap_or(MIN_TIMELOCK_SECS)
    }

    pub fn get_action(env: Env, action_id: u64) -> Option<TimelockAction> {
        let key = DataKey::Action(action_id);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn get_param_i128(env: Env, param: Symbol) -> Option<i128> {
        let key = DataKey::ParamI128(param);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn get_param_addr(env: Env, param: Symbol) -> Option<Address> {
        let key = DataKey::ParamAddr(param);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    // ------------------------------------------------------------------------
    // Internal Helpers
    // ------------------------------------------------------------------------

    fn require_admin(env: &Env) -> Result<Address, GovError> {
        let admin: Address = env
            .storage()
            .instance()
            .get(&DataKey::Admin)
            .ok_or(GovError::NotInitialized)?;
        admin.require_auth();
        Ok(admin)
    }

    fn queue_inner(env: &Env, kind: ActionKind) -> Result<u64, GovError> {
        bump_instance(env);
        let delay: u64 = env
            .storage()
            .instance()
            .get(&DataKey::TimelockDelay)
            .unwrap_or(MIN_TIMELOCK_SECS);
        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextActionId)
            .unwrap_or(1);
        let now = env.ledger().timestamp();
        let execute_after = now.checked_add(delay).unwrap();
        let action = TimelockAction {
            id,
            kind: kind.clone(),
            queued_at: now,
            execute_after,
            executed: false,
            cancelled: false,
        };
        let key = DataKey::Action(id);
        env.storage().persistent().set(&key, &action);
        bump_persistent(env, &key);
        env.storage()
            .instance()
            .set(&DataKey::NextActionId, &(id + 1));

        env.events().publish(
            (symbol_short!("gov"), symbol_short!("queued")),
            (id, execute_after),
        );
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::{Address as _, Ledger};

    #[test]
    fn test_timelock_two_step_admin_and_fee_ceilings() {
        let env = Env::default();
        env.mock_all_auths();
        let id = env.register(Governance, ());
        let client = GovernanceClient::new(&env, &id);

        let admin1 = Address::generate(&env);
        let admin2 = Address::generate(&env);

        // Rejects timelock outside 48h..=72h
        assert_eq!(
            client.try_initialize(&admin1, &1000u64),
            Err(Ok(GovError::InvalidTimelock))
        );
        client.initialize(&admin1, &MIN_TIMELOCK_SECS);
        assert_eq!(client.get_admin(), admin1);

        // Fee ceilings enforced
        assert_eq!(
            client.try_queue_param_i128(&Symbol::new(&env, "curve_fee_bps"), &201),
            Err(Ok(GovError::FeeCeilingExceeded))
        );
        assert_eq!(
            client.try_queue_param_i128(&Symbol::new(&env, "amm_max_fee_bps"), &101),
            Err(Ok(GovError::FeeCeilingExceeded))
        );
        assert_eq!(
            client.try_queue_param_i128(&Symbol::new(&env, "market_fee_bps"), &501),
            Err(Ok(GovError::FeeCeilingExceeded))
        );

        // Valid param queued and blocked before 48h
        let act_id = client.queue_param_i128(&Symbol::new(&env, "curve_fee_bps"), &150);
        assert_eq!(
            client.try_execute_action(&act_id),
            Err(Ok(GovError::TimelockNotElapsed))
        );

        // Advance 48h and execute
        env.ledger().with_mut(|l| l.timestamp += MIN_TIMELOCK_SECS);
        client.execute_action(&act_id);
        assert_eq!(
            client.get_param_i128(&Symbol::new(&env, "curve_fee_bps")),
            Some(150)
        );

        // Two-step admin transfer
        client.propose_admin(&admin2);
        assert_eq!(client.get_admin(), admin1);
        assert_eq!(client.get_pending_admin(), Some(admin2.clone()));
        client.accept_admin();
        assert_eq!(client.get_admin(), admin2);
        assert_eq!(client.get_pending_admin(), None);
    }
}
