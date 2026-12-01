#![no_std]

//! Saturn Fixed-Supply SEP-41 Token (`decimals = 7`, Zero Post-Genesis Mint Authority).
//!
//! Security & TTL Hardening:
//! - 100% of fixed supply is minted once in `__constructor` (no `mint()` entrypoint exists).
//! - Every `transfer` / `transfer_from` auto-extends `Persistent` TTLs on `Balance(BlackHole)`
//!   and `Balance(StakingPool)` so low-volume tokens never brick on archived sink balances.
//! - `make_immutable()` verifies on-chain that `metadata_uri` starts with `ar://` or `ipfs://`
//!   before permanently revoking metadata mutability.

use saturn_math::{
    DECIMALS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, PERSISTENT_BUMP_AMOUNT,
    PERSISTENT_LIFETIME_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token::TokenInterface,
    Address, Env, MuxedAddress, String,
};

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum TokenError {
    InvalidAmount = 1,
    InsufficientBalance = 2,
    InsufficientAllowance = 3,
    InvalidExpiration = 4,
    MetadataImmutable = 5,
    InvalidImmutableUri = 6,
    Unauthorized = 7,
    StakingPoolAlreadySet = 8,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllowanceKey {
    pub from: Address,
    pub spender: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AllowanceValue {
    pub amount: i128,
    pub expiration_ledger: u32,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TokenMetadata {
    pub name: String,
    pub symbol: String,
    pub creator: Address,
    pub factory: Address,
    pub metadata_uri: String,
    pub is_immutable: bool,
    pub total_supply: i128,
    pub black_hole: Address,
    pub staking_pool: Option<Address>,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Metadata,
    Balance(Address),
    Allowance(AllowanceKey),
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

fn read_balance(env: &Env, addr: &Address) -> i128 {
    let key = DataKey::Balance(addr.clone());
    match env.storage().persistent().get::<DataKey, i128>(&key) {
        Some(bal) => {
            bump_persistent(env, &key);
            bal
        }
        None => 0,
    }
}

fn write_balance(env: &Env, addr: &Address, amount: i128) {
    let key = DataKey::Balance(addr.clone());
    env.storage().persistent().set(&key, &amount);
    bump_persistent(env, &key);
}

/// Auto-extends `Balance(BlackHole)` and `Balance(StakingPool)` TTLs on transfers.
fn bump_protocol_sink_ttls(env: &Env) {
    if let Some(meta) = env
        .storage()
        .instance()
        .get::<DataKey, TokenMetadata>(&DataKey::Metadata)
    {
        bump_persistent(env, &DataKey::Balance(meta.black_hole));
        if let Some(pool) = meta.staking_pool {
            bump_persistent(env, &DataKey::Balance(pool));
        }
    }
}

/// Verifies `uri` starts with `ar://` or `ipfs://` (rejects mutable `http://` / `https://`).
fn is_permanent_uri(uri: &String) -> bool {
    let len = uri.len() as usize;
    if !(6..=512).contains(&len) {
        return false;
    }
    let mut buf = [0u8; 512];
    uri.copy_into_slice(&mut buf[..len]);
    let is_ar = len > 5 && &buf[..5] == b"ar://";
    let is_ipfs = len > 7 && &buf[..7] == b"ipfs://";
    is_ar || is_ipfs
}

#[contract]
pub struct SaturnToken;

#[contractimpl]
impl SaturnToken {
    /// Atomic constructor: mints 100% of fixed `total_supply` once to `initial_holder`.
    #[allow(clippy::too_many_arguments)]
    pub fn __constructor(
        env: Env,
        name: String,
        symbol: String,
        total_supply: i128,
        initial_holder: Address,
        creator: Address,
        factory: Address,
        metadata_uri: String,
        black_hole: Address,
    ) {
        assert!(total_supply > 0, "total_supply must be > 0");
        let meta = TokenMetadata {
            name,
            symbol,
            creator,
            factory,
            metadata_uri,
            is_immutable: false,
            total_supply,
            black_hole,
            staking_pool: None,
        };
        env.storage().instance().set(&DataKey::Metadata, &meta);
        write_balance(&env, &initial_holder, total_supply);
        bump_instance(&env);
    }

    /// Links the graduated `StakingPool` once (callable by `factory`) so `transfer()` auto-bumps its TTL.
    pub fn set_staking_pool(env: Env, staking_pool: Address) -> Result<(), TokenError> {
        bump_instance(&env);
        let mut meta: TokenMetadata = env
            .storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized");
        meta.factory.require_auth();
        if meta.staking_pool.is_some() {
            return Err(TokenError::StakingPoolAlreadySet);
        }
        meta.staking_pool = Some(staking_pool);
        env.storage().instance().set(&DataKey::Metadata, &meta);
        Ok(())
    }

    /// Updates token metadata URI while mutable (creator only).
    pub fn set_metadata_uri(env: Env, new_uri: String) -> Result<(), TokenError> {
        bump_instance(&env);
        let mut meta: TokenMetadata = env
            .storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized");
        meta.creator.require_auth();
        if meta.is_immutable {
            return Err(TokenError::MetadataImmutable);
        }
        meta.metadata_uri = new_uri.clone();
        env.storage().instance().set(&DataKey::Metadata, &meta);
        env.events()
            .publish((symbol_short!("token"), symbol_short!("uri")), new_uri);
        Ok(())
    }

    /// Permanently locks metadata ONLY if `metadata_uri` starts with `ar://` or `ipfs://`.
    pub fn make_immutable(env: Env) -> Result<(), TokenError> {
        bump_instance(&env);
        let mut meta: TokenMetadata = env
            .storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized");
        meta.creator.require_auth();
        if meta.is_immutable {
            return Ok(());
        }
        if !is_permanent_uri(&meta.metadata_uri) {
            return Err(TokenError::InvalidImmutableUri);
        }
        meta.is_immutable = true;
        env.storage().instance().set(&DataKey::Metadata, &meta);
        env.events().publish(
            (symbol_short!("token"), symbol_short!("immut")),
            meta.metadata_uri,
        );
        Ok(())
    }

    pub fn total_supply(env: Env) -> i128 {
        bump_instance(&env);
        let meta: TokenMetadata = env
            .storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized");
        meta.total_supply
    }

    pub fn get_metadata(env: Env) -> TokenMetadata {
        bump_instance(&env);
        env.storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized")
    }
}

#[contractimpl]
impl TokenInterface for SaturnToken {
    fn allowance(env: Env, from: Address, spender: Address) -> i128 {
        bump_instance(&env);
        let key = DataKey::Allowance(AllowanceKey { from, spender });
        match env.storage().temporary().get::<DataKey, AllowanceValue>(&key) {
            Some(val) if val.expiration_ledger >= env.ledger().sequence() => val.amount,
            _ => 0,
        }
    }

    fn approve(env: Env, from: Address, spender: Address, amount: i128, live_until_ledger: u32) {
        from.require_auth();
        assert!(amount >= 0, "negative amount");
        let cur_ledger = env.ledger().sequence();
        assert!(
            amount == 0 || live_until_ledger >= cur_ledger,
            "live_until_ledger < current"
        );
        bump_instance(&env);

        let key = DataKey::Allowance(AllowanceKey {
            from: from.clone(),
            spender: spender.clone(),
        });
        let val = AllowanceValue {
            amount,
            expiration_ledger: live_until_ledger,
        };
        env.storage().temporary().set(&key, &val);
        if amount > 0 {
            let ttl = live_until_ledger
                .saturating_sub(cur_ledger)
                .saturating_add(1);
            env.storage().temporary().extend_ttl(&key, ttl, ttl);
        }

        env.events().publish(
            (symbol_short!("approve"), from, spender),
            (amount, live_until_ledger),
        );
    }

    fn balance(env: Env, id: Address) -> i128 {
        bump_instance(&env);
        read_balance(&env, &id)
    }

    fn transfer(env: Env, from: Address, to: MuxedAddress, amount: i128) {
        from.require_auth();
        assert!(amount >= 0, "negative amount");
        bump_instance(&env);

        let to_addr = to.address();
        if amount > 0 && from != to_addr {
            let from_bal = read_balance(&env, &from);
            assert!(from_bal >= amount, "insufficient balance");
            write_balance(&env, &from, from_bal - amount);
            let to_bal = read_balance(&env, &to_addr);
            write_balance(&env, &to_addr, to_bal + amount);
        }

        bump_protocol_sink_ttls(&env);
        env.events()
            .publish((symbol_short!("transfer"), from, to_addr), amount);
    }

    fn transfer_from(env: Env, spender: Address, from: Address, to: Address, amount: i128) {
        spender.require_auth();
        assert!(amount >= 0, "negative amount");
        bump_instance(&env);

        let allow_key = DataKey::Allowance(AllowanceKey {
            from: from.clone(),
            spender: spender.clone(),
        });
        let mut allow: AllowanceValue = env
            .storage()
            .temporary()
            .get(&allow_key)
            .expect("insufficient allowance");
        assert!(
            allow.expiration_ledger >= env.ledger().sequence() && allow.amount >= amount,
            "insufficient allowance"
        );
        allow.amount -= amount;
        env.storage().temporary().set(&allow_key, &allow);

        if amount > 0 && from != to {
            let from_bal = read_balance(&env, &from);
            assert!(from_bal >= amount, "insufficient balance");
            write_balance(&env, &from, from_bal - amount);
            let to_bal = read_balance(&env, &to);
            write_balance(&env, &to, to_bal + amount);
        }

        bump_protocol_sink_ttls(&env);
        env.events()
            .publish((symbol_short!("transfer"), from, to), amount);
    }

    fn burn(env: Env, from: Address, amount: i128) {
        from.require_auth();
        assert!(amount >= 0, "negative amount");
        bump_instance(&env);

        if amount > 0 {
            let from_bal = read_balance(&env, &from);
            assert!(from_bal >= amount, "insufficient balance");
            write_balance(&env, &from, from_bal - amount);

            let mut meta: TokenMetadata = env
                .storage()
                .instance()
                .get(&DataKey::Metadata)
                .expect("not initialized");
            meta.total_supply -= amount;
            env.storage().instance().set(&DataKey::Metadata, &meta);
        }
        env.events()
            .publish((symbol_short!("burn"), from), amount);
    }

    fn burn_from(env: Env, spender: Address, from: Address, amount: i128) {
        spender.require_auth();
        assert!(amount >= 0, "negative amount");
        bump_instance(&env);

        let allow_key = DataKey::Allowance(AllowanceKey {
            from: from.clone(),
            spender: spender.clone(),
        });
        let mut allow: AllowanceValue = env
            .storage()
            .temporary()
            .get(&allow_key)
            .expect("insufficient allowance");
        assert!(
            allow.expiration_ledger >= env.ledger().sequence() && allow.amount >= amount,
            "insufficient allowance"
        );
        allow.amount -= amount;
        env.storage().temporary().set(&allow_key, &allow);

        if amount > 0 {
            let from_bal = read_balance(&env, &from);
            assert!(from_bal >= amount, "insufficient balance");
            write_balance(&env, &from, from_bal - amount);

            let mut meta: TokenMetadata = env
                .storage()
                .instance()
                .get(&DataKey::Metadata)
                .expect("not initialized");
            meta.total_supply -= amount;
            env.storage().instance().set(&DataKey::Metadata, &meta);
        }
        env.events()
            .publish((symbol_short!("burn"), from), amount);
    }

    fn decimals(env: Env) -> u32 {
        bump_instance(&env);
        DECIMALS
    }

    fn name(env: Env) -> String {
        bump_instance(&env);
        let meta: TokenMetadata = env
            .storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized");
        meta.name
    }

    fn symbol(env: Env) -> String {
        bump_instance(&env);
        let meta: TokenMetadata = env
            .storage()
            .instance()
            .get(&DataKey::Metadata)
            .expect("not initialized");
        meta.symbol
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use soroban_sdk::testutils::Address as _;

    #[test]
    fn test_make_immutable_enforces_ar_or_ipfs() {
        let env = Env::default();
        env.mock_all_auths();
        let creator = Address::generate(&env);
        let holder = Address::generate(&env);
        let bh = Address::generate(&env);
        let id = env.register(
            SaturnToken,
            (
                String::from_str(&env, "Saturn"),
                String::from_str(&env, "STRN"),
                saturn_math::STRN_TOTAL_SUPPLY,
                holder.clone(),
                creator.clone(),
                holder.clone(),
                String::from_str(&env, "https://mutable.example.com/meta.json"),
                bh,
            ),
        );
        let client = SaturnTokenClient::new(&env, &id);
        assert_eq!(client.decimals(), 7);
        assert_eq!(client.total_supply(), saturn_math::STRN_TOTAL_SUPPLY);

        // Rejects https://
        assert_eq!(
            client.try_make_immutable(),
            Err(Ok(TokenError::InvalidImmutableUri))
        );

        // Accepts ar://
        client.set_metadata_uri(&String::from_str(&env, "ar://txid1234567890"));
        client.make_immutable();
        assert!(client.get_metadata().is_immutable);

        // Subsequent URI edit rejected
        assert_eq!(
            client.try_set_metadata_uri(&String::from_str(&env, "ipfs://QmNewHash")),
            Err(Ok(TokenError::MetadataImmutable))
        );
    }
}
