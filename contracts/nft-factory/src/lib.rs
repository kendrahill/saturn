#![no_std]

//! Saturn NFTFactory — No-Code SEP-50 Collection Launchpad.
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Collection deploy fee: `50 XLM` (minus holder discount) + optional Reflector overage (`> 25 MB`) -> `FeeRouter`.
//! - `lock_collection()` verifies on-chain that `base_uri` starts with `ar://` or `ipfs://`
//!   before permanently revoking metadata, royalty, and supply mutability.
//! - `paused: bool` applies STRICTLY to primary `mint()`, NEVER to SEP-50 `transfer()`.
//! - Primary mint fee (`2.50%`, min `0.50 XLM`):
//!   - If `mint_price >= 20 XLM`: `2.50%` deducted from `mint_price` (creator proceeds -> `claimable_xlm`).
//!   - If `mint_price < 20 XLM` (incl. `0 XLM` Free Mints): **additive** `0.50 XLM` protocol fee
//!     (minus holder discount) paid ON TOP by minter; `100%` of `mint_price` -> `claimable_xlm[creator]`.

use saturn_math::{
    mul_div_floor, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD, LAUNCH_CREATION_FEE_XLM,
    PERSISTENT_BUMP_AMOUNT, PERSISTENT_LIFETIME_THRESHOLD, STROOP,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, BytesN,
    Env, IntoVal, String, Symbol, Val, Vec,
};

pub const MAX_ROYALTY_BPS: u32 = 1_000; // 10.00%
pub const PRIMARY_MINT_FEE_BPS: i128 = 250; // 2.50%
pub const MIN_MINT_FEE_STROOPS: i128 = 5_000_000; // 0.50 XLM floor
pub const MINT_FLOOR_THRESHOLD_STROOPS: i128 = 20 * STROOP; // 20 XLM

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum NftError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidParams = 3,
    RoyaltyTooHigh = 4,
    CollectionNotFound = 5,
    CollectionLocked = 6,
    InvalidPermanentUri = 7,
    MintPaused = 8,
    SoldOut = 9,
    TokenNotFound = 10,
    Unauthorized = 11,
    NothingToClaim = 12,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NftFactoryConfig {
    pub governance: Address,
    pub xlm_token: Address,
    pub fee_router: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Collection {
    pub id: u64,
    pub creator: Address,
    pub name: String,
    pub symbol: String,
    pub base_uri: String,
    pub max_supply: u64,
    pub minted: u64,
    pub mint_price_xlm: i128,
    pub royalty_bps: u32,
    /// Applies STRICTLY to primary `mint()`, NEVER to SEP-50 `transfer()`.
    pub mint_paused: bool,
    pub is_locked: bool,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    NextCollectionId,
    Collection(u64),
    TokenOwner(u64, u64),    // (collection_id, token_id)
    TokenApproval(u64, u64), // (collection_id, token_id)
    ClaimableXlm(Address),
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
pub struct NFTFactory;

#[contractimpl]
impl NFTFactory {
    pub fn initialize(
        env: Env,
        governance: Address,
        xlm_token: Address,
        fee_router: Address,
    ) -> Result<(), NftError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(NftError::AlreadyInitialized);
        }
        env.storage().instance().set(
            &DataKey::Config,
            &NftFactoryConfig {
                governance,
                xlm_token,
                fee_router,
            },
        );
        env.storage()
            .instance()
            .set(&DataKey::NextCollectionId, &1u64);
        bump_instance(&env);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), NftError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    /// Deploys a new SEP-50 collection (`50 XLM` minus holder discount + optional `> 25 MB` overage -> `FeeRouter`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_collection(
        env: Env,
        creator: Address,
        name: String,
        symbol: String,
        base_uri: String,
        max_supply: u64,
        mint_price_xlm: i128,
        royalty_bps: u32,
        overage_xlm: i128,
    ) -> Result<u64, NftError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        if max_supply == 0 || mint_price_xlm < 0 || overage_xlm < 0 {
            return Err(NftError::InvalidParams);
        }
        if royalty_bps > MAX_ROYALTY_BPS {
            return Err(NftError::RoyaltyTooHigh);
        }

        let disc = Self::query_discount_pct(&env, &cfg.fee_router, &creator);
        let base_fee =
            mul_div_floor(LAUNCH_CREATION_FEE_XLM, (100 - disc.min(35)) as i128, 100);
        let total_fee = base_fee + overage_xlm;
        Self::route_fee(&env, &cfg, &creator, total_fee);

        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextCollectionId)
            .unwrap_or(1);

        let col = Collection {
            id,
            creator: creator.clone(),
            name,
            symbol,
            base_uri,
            max_supply,
            minted: 0,
            mint_price_xlm,
            royalty_bps,
            mint_paused: false,
            is_locked: false,
        };
        let key = DataKey::Collection(id);
        env.storage().persistent().set(&key, &col);
        bump_persistent(&env, &key);
        env.storage()
            .instance()
            .set(&DataKey::NextCollectionId, &(id + 1));

        env.events().publish(
            (symbol_short!("nft"), symbol_short!("new_col")),
            (id, creator, max_supply, mint_price_xlm, royalty_bps),
        );
        Ok(id)
    }

    /// Updates mutable collection settings BEFORE `lock_collection()`.
    pub fn update_collection(
        env: Env,
        collection_id: u64,
        new_base_uri: String,
        new_royalty_bps: u32,
    ) -> Result<(), NftError> {
        bump_instance(&env);
        let key = DataKey::Collection(collection_id);
        let mut col: Collection = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(NftError::CollectionNotFound)?;
        col.creator.require_auth();
        if col.is_locked {
            return Err(NftError::CollectionLocked);
        }
        if new_royalty_bps > MAX_ROYALTY_BPS {
            return Err(NftError::RoyaltyTooHigh);
        }
        col.base_uri = new_base_uri;
        col.royalty_bps = new_royalty_bps;
        env.storage().persistent().set(&key, &col);
        bump_persistent(&env, &key);
        Ok(())
    }

    /// Permanently locks collection ONLY IF `base_uri` starts with `ar://` or `ipfs://`.
    pub fn lock_collection(env: Env, collection_id: u64) -> Result<(), NftError> {
        bump_instance(&env);
        let key = DataKey::Collection(collection_id);
        let mut col: Collection = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(NftError::CollectionNotFound)?;
        col.creator.require_auth();
        if col.is_locked {
            return Ok(());
        }
        if !is_permanent_uri(&col.base_uri) {
            return Err(NftError::InvalidPermanentUri);
        }
        col.is_locked = true;
        env.storage().persistent().set(&key, &col);
        bump_persistent(&env, &key);
        env.events().publish(
            (symbol_short!("nft"), symbol_short!("locked")),
            (collection_id, col.base_uri),
        );
        Ok(())
    }

    /// Mint-only pause toggle (NEVER restricts secondary SEP-50 `transfer()`).
    pub fn set_mint_paused(env: Env, collection_id: u64, paused: bool) -> Result<(), NftError> {
        bump_instance(&env);
        let key = DataKey::Collection(collection_id);
        let mut col: Collection = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(NftError::CollectionNotFound)?;
        col.creator.require_auth();
        col.mint_paused = paused;
        env.storage().persistent().set(&key, &col);
        bump_persistent(&env, &key);
        Ok(())
    }

    /// Primary Launchpad Mint with additive `0.50 XLM` floor on `< 20 XLM` and `0 XLM` Free Mints.
    /// Returns `(token_id, protocol_fee_paid, creator_accrued)`.
    pub fn mint(
        env: Env,
        minter: Address,
        collection_id: u64,
    ) -> Result<(u64, i128, i128), NftError> {
        minter.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        let key = DataKey::Collection(collection_id);
        let mut col: Collection = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(NftError::CollectionNotFound)?;
        if col.mint_paused {
            return Err(NftError::MintPaused);
        }
        if col.minted >= col.max_supply {
            return Err(NftError::SoldOut);
        }

        let disc = Self::query_discount_pct(&env, &cfg.fee_router, &minter);
        let (protocol_fee, creator_xlm) = if col.mint_price_xlm >= MINT_FLOOR_THRESHOLD_STROOPS {
            // Deducted 2.50% from mint_price
            let base_fee = mul_div_floor(col.mint_price_xlm, PRIMARY_MINT_FEE_BPS, 10_000);
            let actual_fee = mul_div_floor(base_fee, (100 - disc.min(35)) as i128, 100);
            let creator_share = col.mint_price_xlm - base_fee;
            (actual_fee, creator_share)
        } else {
            // Additive 0.50 XLM protocol fee (minus holder discount) paid ON TOP by minter;
            // 100% of mint_price -> Creator pull vault (supports 0 XLM Free Mints cleanly!)
            let actual_fee = mul_div_floor(MIN_MINT_FEE_STROOPS, (100 - disc.min(35)) as i128, 100);
            (actual_fee, col.mint_price_xlm)
        };

        if protocol_fee > 0 {
            Self::route_fee(&env, &cfg, &minter, protocol_fee);
        }
        if creator_xlm > 0 {
            token::Client::new(&env, &cfg.xlm_token).transfer(
                &minter,
                &env.current_contract_address(),
                &creator_xlm,
            );
            let ckey = DataKey::ClaimableXlm(col.creator.clone());
            let cur: i128 = env.storage().persistent().get(&ckey).unwrap_or(0);
            env.storage().persistent().set(&ckey, &(cur + creator_xlm));
            bump_persistent(&env, &ckey);
        }

        col.minted += 1;
        let token_id = col.minted;
        env.storage().persistent().set(&key, &col);
        bump_persistent(&env, &key);

        let okey = DataKey::TokenOwner(collection_id, token_id);
        env.storage().persistent().set(&okey, &minter);
        bump_persistent(&env, &okey);

        env.events().publish(
            (symbol_short!("nft"), symbol_short!("mint")),
            (collection_id, token_id, minter, protocol_fee, creator_xlm),
        );
        Ok((token_id, protocol_fee, creator_xlm))
    }

    // ------------------------------------------------------------------------
    // SEP-50 Transfer & Approval (NEVER Blocked by `mint_paused`)
    // ------------------------------------------------------------------------

    pub fn approve(
        env: Env,
        owner: Address,
        spender: Option<Address>,
        collection_id: u64,
        token_id: u64,
    ) -> Result<(), NftError> {
        owner.require_auth();
        bump_instance(&env);
        let cur_owner: Address = env
            .storage()
            .persistent()
            .get(&DataKey::TokenOwner(collection_id, token_id))
            .ok_or(NftError::TokenNotFound)?;
        if cur_owner != owner {
            return Err(NftError::Unauthorized);
        }
        let akey = DataKey::TokenApproval(collection_id, token_id);
        match spender {
            Some(s) => {
                env.storage().persistent().set(&akey, &s);
                bump_persistent(&env, &akey);
            }
            None => env.storage().persistent().remove(&akey),
        }
        Ok(())
    }

    pub fn transfer(
        env: Env,
        spender: Address,
        from: Address,
        to: Address,
        collection_id: u64,
        token_id: u64,
    ) -> Result<(), NftError> {
        spender.require_auth();
        bump_instance(&env);
        let okey = DataKey::TokenOwner(collection_id, token_id);
        let cur_owner: Address = env
            .storage()
            .persistent()
            .get(&okey)
            .ok_or(NftError::TokenNotFound)?;
        if cur_owner != from {
            return Err(NftError::Unauthorized);
        }
        if spender != from {
            let approved: Option<Address> = env
                .storage()
                .persistent()
                .get(&DataKey::TokenApproval(collection_id, token_id));
            if approved != Some(spender) {
                return Err(NftError::Unauthorized);
            }
        }
        env.storage()
            .persistent()
            .remove(&DataKey::TokenApproval(collection_id, token_id));
        env.storage().persistent().set(&okey, &to);
        bump_persistent(&env, &okey);
        Ok(())
    }

    /// Pull-based Creator XLM claim for primary mint proceeds.
    pub fn claim_creator_xlm(env: Env, creator: Address) -> Result<i128, NftError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let key = DataKey::ClaimableXlm(creator.clone());
        let amount: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if amount <= 0 {
            return Err(NftError::NothingToClaim);
        }
        env.storage().persistent().set(&key, &0i128);
        bump_persistent(&env, &key);
        token::Client::new(&env, &cfg.xlm_token).transfer(
            &env.current_contract_address(),
            &creator,
            &amount,
        );
        Ok(amount)
    }

    // ------------------------------------------------------------------------
    // Read-Only Getters
    // ------------------------------------------------------------------------

    pub fn get_collection(env: Env, collection_id: u64) -> Option<Collection> {
        let key = DataKey::Collection(collection_id);
        let res = env.storage().persistent().get(&key);
        if res.is_some() {
            bump_persistent(&env, &key);
        }
        res
    }

    pub fn owner_of(env: Env, collection_id: u64, token_id: u64) -> Option<Address> {
        env.storage()
            .persistent()
            .get(&DataKey::TokenOwner(collection_id, token_id))
    }

    pub fn get_royalty_info(env: Env, collection_id: u64) -> Option<(Address, u32)> {
        let col: Collection = env
            .storage()
            .persistent()
            .get(&DataKey::Collection(collection_id))?;
        Some((col.creator, col.royalty_bps))
    }

    pub fn get_claimable_xlm(env: Env, creator: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::ClaimableXlm(creator))
            .unwrap_or(0)
    }

    fn load_config(env: &Env) -> Result<NftFactoryConfig, NftError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(NftError::NotInitialized)
    }

    fn query_discount_pct(env: &Env, fee_router: &Address, user: &Address) -> u32 {
        env.invoke_contract(
            fee_router,
            &Symbol::new(env, "get_discount_pct"),
            vec![env, user.clone().into_val(env)],
        )
    }

    fn route_fee(env: &Env, cfg: &NftFactoryConfig, payer: &Address, amount: i128) {
        if amount <= 0 {
            return;
        }
        token::Client::new(env, &cfg.xlm_token).transfer(payer, &cfg.fee_router, &amount);
        let args: Vec<Val> = vec![env, amount.into_val(env), true.into_val(env)];
        env.invoke_contract::<Val>(&cfg.fee_router, &Symbol::new(env, "route_xlm"), args);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saturn_amm::SaturnAMM;
    use saturn_black_hole::BlackHole;
    use saturn_fee_router::{FeeRouter, FeeRouterClient};
    use saturn_governance::Governance;
    use soroban_sdk::{
        testutils::{Address as _, EnvTestConfig},
        token::StellarAssetClient,
    };

    #[test]
    fn test_free_mint_additive_floor_ar_lock_and_mint_only_pause() {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.mock_all_auths();

        let admin = Address::generate(&env);
        let foundation = Address::generate(&env);
        let xlm_id = env.register_stellar_asset_contract_v2(admin.clone()).address();
        let gov_id = env.register(Governance, ());
        let bh_id = env.register(BlackHole, ());
        let amm_id = env.register(SaturnAMM, ());
        let router_id = env.register(FeeRouter, ());
        let nft_id = env.register(NFTFactory, ());

        FeeRouterClient::new(&env, &router_id).initialize(&gov_id, &foundation, &xlm_id, &amm_id, &bh_id);
        let nft = NFTFactoryClient::new(&env, &nft_id);
        nft.initialize(&gov_id, &xlm_id, &router_id);

        let creator = Address::generate(&env);
        let minter = Address::generate(&env);
        let buyer = Address::generate(&env);
        StellarAssetClient::new(&env, &xlm_id).mint(&creator, &(500 * STROOP));
        StellarAssetClient::new(&env, &xlm_id).mint(&minter, &(100 * STROOP));

        // 0 XLM Free Mint collection with mutable https:// URI initially
        let col_id = nft.create_collection(
            &creator,
            &String::from_str(&env, "Saturn Rings"),
            &String::from_str(&env, "RING"),
            &String::from_str(&env, "https://mutable.example.com/"),
            &100u64,
            &0i128, // 0 XLM Free Mint!
            &500u32, // 5% royalty
            &0i128,
        );

        // lock_collection() MUST reject https://
        assert_eq!(
            nft.try_lock_collection(&col_id),
            Err(Ok(NftError::InvalidPermanentUri))
        );
        // Update to ar:// and lock permanently
        nft.update_collection(&col_id, &String::from_str(&env, "ar://saturn-rings-manifest/"), &500u32);
        nft.lock_collection(&col_id);
        assert!(nft.get_collection(&col_id).unwrap().is_locked);

        // 0 XLM Free Mint MUST charge additive 0.50 XLM protocol fee & 0 XLM creator share
        let (tok_id, proto_fee, creator_share) = nft.mint(&minter, &col_id);
        assert_eq!(tok_id, 1);
        assert_eq!(proto_fee, MIN_MINT_FEE_STROOPS);
        assert_eq!(creator_share, 0);

        // Mint-only pause blocks mint() but NEVER blocks secondary SEP-50 transfer()!
        nft.set_mint_paused(&col_id, &true);
        assert_eq!(nft.try_mint(&minter, &col_id), Err(Ok(NftError::MintPaused)));
        nft.transfer(&minter, &minter, &buyer, &col_id, &tok_id);
        assert_eq!(nft.owner_of(&col_id, &tok_id), Some(buyer));
    }
}
