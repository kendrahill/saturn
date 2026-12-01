#![no_std]

//! Saturn Unified Marketplace & BidEscrow (SEP-50 NFTs + `.xlm` Domains).
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Individual `Persistent` `DataKey::Listing(id)` & `DataKey::Bid(id)` entries (zero unbounded maps/vecs).
//! - `2.00%` protocol fee (discounted by holder tier) -> `FeeRouter`; `0%–10%` creator royalties
//!   accrued to pull-based `claimable_xlm[creator]`.
//! - `BidEscrow.accept_bid()` enforces seller-signed `min_net_seller_xlm` floor (defeating
//!   pre-lock royalty-hike front-running).
//! - Outbid/cancel refunds & seller payouts use `try_transfer` -> `claimable_xlm[recipient]` fallback
//!   (zero permanent DoS on deleted/merged Classic `G...` accounts!).
//! - `.xlm` domain listings & bids strictly validate `registration_epoch == expected_epoch` AND
//!   `expires_at >= now + 7 days`.

use saturn_math::{
    mul_div_floor, DAY_SECS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD,
    PERSISTENT_BUMP_AMOUNT, PERSISTENT_LIFETIME_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, Bytes,
    BytesN, Env, IntoVal, String, Symbol, Val, Vec,
};

pub const MARKETPLACE_FEE_BPS: i128 = 200; // 2.00%
pub const MIN_DOMAIN_EXPIRY_BUFFER_SECS: u64 = 7 * DAY_SECS; // >= 7 days

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum MarketError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidPrice = 3,
    ListingNotFound = 4,
    ListingInactive = 5,
    BidNotFound = 6,
    BidInactive = 7,
    Unauthorized = 8,
    DomainEpochMismatch = 9,
    DomainExpiryTooClose = 10,
    DomainNotFound = 11,
    MinNetSellerNotMet = 12,
    NothingToClaim = 13,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetKind {
    Nft(Address, u64, u64),              // (nft_factory, collection_id, token_id)
    XlmDomain(Address, BytesN<32>, u64), // (xlm_registry, domain_token_id, expected_epoch)
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MarketConfig {
    pub governance: Address,
    pub xlm_token: Address,
    pub fee_router: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Listing {
    pub id: u64,
    pub seller: Address,
    pub asset: AssetKind,
    pub price_xlm: i128,
    pub active: bool,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bid {
    pub id: u64,
    pub bidder: Address,
    pub asset: AssetKind,
    pub bid_xlm: i128,
    pub active: bool,
}

/// Mirror of `XLMRegistry::DomainRecord` for cross-contract decoding.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainRecordView {
    pub label: String,
    pub token_id: BytesN<32>,
    pub owner: Address,
    pub resolved_address: Address,
    pub text_payload: Bytes,
    pub expires_at: u64,
    pub registration_epoch: u64,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    NextListingId,
    NextBidId,
    Listing(u64),
    Bid(u64),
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

#[contract]
pub struct Marketplace;

#[contractimpl]
impl Marketplace {
    pub fn initialize(
        env: Env,
        governance: Address,
        xlm_token: Address,
        fee_router: Address,
    ) -> Result<(), MarketError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(MarketError::AlreadyInitialized);
        }
        env.storage().instance().set(
            &DataKey::Config,
            &MarketConfig {
                governance,
                xlm_token,
                fee_router,
            },
        );
        env.storage().instance().set(&DataKey::NextListingId, &1u64);
        env.storage().instance().set(&DataKey::NextBidId, &1u64);
        bump_instance(&env);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), MarketError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Fixed-Price Listings (SEP-50 NFTs & .xlm Domains)
    // ------------------------------------------------------------------------

    pub fn create_listing(
        env: Env,
        seller: Address,
        asset: AssetKind,
        price_xlm: i128,
    ) -> Result<u64, MarketError> {
        seller.require_auth();
        bump_instance(&env);
        if price_xlm <= 0 {
            return Err(MarketError::InvalidPrice);
        }

        Self::validate_asset(&env, &asset, Some(&seller))?;

        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextListingId)
            .unwrap_or(1);
        let listing = Listing {
            id,
            seller: seller.clone(),
            asset,
            price_xlm,
            active: true,
        };
        let key = DataKey::Listing(id);
        env.storage().persistent().set(&key, &listing);
        bump_persistent(&env, &key);
        env.storage()
            .instance()
            .set(&DataKey::NextListingId, &(id + 1));

        env.events().publish(
            (symbol_short!("mkt"), symbol_short!("list")),
            (id, seller, price_xlm),
        );
        Ok(id)
    }

    pub fn cancel_listing(env: Env, listing_id: u64) -> Result<(), MarketError> {
        bump_instance(&env);
        let key = DataKey::Listing(listing_id);
        let mut listing: Listing = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(MarketError::ListingNotFound)?;
        listing.seller.require_auth();
        listing.active = false;
        env.storage().persistent().set(&key, &listing);
        bump_persistent(&env, &key);
        Ok(())
    }

    pub fn buy_listing(env: Env, buyer: Address, listing_id: u64) -> Result<(), MarketError> {
        buyer.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        let key = DataKey::Listing(listing_id);
        let mut listing: Listing = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(MarketError::ListingNotFound)?;
        if !listing.active {
            return Err(MarketError::ListingInactive);
        }

        // Re-verify .xlm expected_epoch & >= 7d expiry at settlement time!
        Self::validate_asset(&env, &listing.asset, Some(&listing.seller))?;

        listing.active = false;
        env.storage().persistent().set(&key, &listing);
        bump_persistent(&env, &key);

        let (net_seller, proto_fee, royalty_amt, royalty_creator) =
            Self::compute_settlement(&env, &cfg, &listing.asset, listing.price_xlm, &buyer);

        let self_addr = env.current_contract_address();
        let xlm = token::Client::new(&env, &cfg.xlm_token);
        let total_buyer_pay = net_seller + proto_fee + royalty_amt;
        xlm.transfer(&buyer, &self_addr, &total_buyer_pay);

        Self::settle_payouts(
            &env,
            &cfg,
            &listing.seller,
            net_seller,
            proto_fee,
            royalty_amt,
            royalty_creator,
        );
        Self::transfer_asset(&env, &listing.asset, &listing.seller, &buyer);

        env.events().publish(
            (symbol_short!("mkt"), symbol_short!("buy")),
            (listing_id, buyer, listing.price_xlm),
        );
        Ok(())
    }

    // ------------------------------------------------------------------------
    // BidEscrow (With `min_net_seller_xlm` Floor & `try_transfer` Refund Fallback)
    // ------------------------------------------------------------------------

    pub fn place_bid(
        env: Env,
        bidder: Address,
        asset: AssetKind,
        bid_xlm: i128,
    ) -> Result<u64, MarketError> {
        bidder.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        if bid_xlm <= 0 {
            return Err(MarketError::InvalidPrice);
        }
        Self::validate_asset(&env, &asset, None)?;

        token::Client::new(&env, &cfg.xlm_token).transfer(
            &bidder,
            &env.current_contract_address(),
            &bid_xlm,
        );

        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextBidId)
            .unwrap_or(1);
        let bid = Bid {
            id,
            bidder: bidder.clone(),
            asset,
            bid_xlm,
            active: true,
        };
        let key = DataKey::Bid(id);
        env.storage().persistent().set(&key, &bid);
        bump_persistent(&env, &key);
        env.storage()
            .instance()
            .set(&DataKey::NextBidId, &(id + 1));

        env.events().publish(
            (symbol_short!("mkt"), symbol_short!("bid")),
            (id, bidder, bid_xlm),
        );
        Ok(id)
    }

    /// Cancels or refunds an active bid using `try_transfer` -> `claimable_xlm[bidder]` fallback.
    pub fn cancel_bid(env: Env, bid_id: u64) -> Result<(), MarketError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let key = DataKey::Bid(bid_id);
        let mut bid: Bid = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(MarketError::BidNotFound)?;
        if !bid.active {
            return Err(MarketError::BidInactive);
        }
        bid.bidder.require_auth();
        bid.active = false;
        env.storage().persistent().set(&key, &bid);
        bump_persistent(&env, &key);

        Self::safe_transfer_or_credit(&env, &cfg.xlm_token, &bid.bidder, bid.bid_xlm);
        Ok(())
    }

    /// Accepts an escrowed bid with strict seller protection (`net_seller >= min_net_seller_xlm`)
    /// defeating pre-lock creator royalty-hike front-running, plus `.xlm` epoch & >= 7d expiry check.
    pub fn accept_bid(
        env: Env,
        seller: Address,
        bid_id: u64,
        min_net_seller_xlm: i128,
    ) -> Result<i128, MarketError> {
        seller.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        let key = DataKey::Bid(bid_id);
        let mut bid: Bid = env
            .storage()
            .persistent()
            .get(&key)
            .ok_or(MarketError::BidNotFound)?;
        if !bid.active {
            return Err(MarketError::BidInactive);
        }

        // Re-validate ownership + .xlm expected_epoch & >= 7d expiry
        Self::validate_asset(&env, &bid.asset, Some(&seller))?;

        let (net_seller, proto_fee, royalty_amt, royalty_creator) =
            Self::compute_settlement(&env, &cfg, &bid.asset, bid.bid_xlm, &seller);

        // Front-run protection: revert if royalty hike pushed net seller proceeds below floor!
        if net_seller < min_net_seller_xlm {
            return Err(MarketError::MinNetSellerNotMet);
        }

        bid.active = false;
        env.storage().persistent().set(&key, &bid);
        bump_persistent(&env, &key);

        // Refund any holder discount savings back to bidder via safe `try_transfer` fallback
        let spent = net_seller + proto_fee + royalty_amt;
        if bid.bid_xlm > spent {
            Self::safe_transfer_or_credit(&env, &cfg.xlm_token, &bid.bidder, bid.bid_xlm - spent);
        }

        Self::settle_payouts(
            &env,
            &cfg,
            &seller,
            net_seller,
            proto_fee,
            royalty_amt,
            royalty_creator,
        );
        Self::transfer_asset(&env, &bid.asset, &seller, &bid.bidder);

        env.events().publish(
            (symbol_short!("mkt"), symbol_short!("acc_bid")),
            (bid_id, seller, bid.bidder, net_seller),
        );
        Ok(net_seller)
    }

    /// Pull-based Claim Center for NFT creator royalties & `BidEscrow` `try_transfer` refund fallbacks.
    pub fn claim_xlm(env: Env, recipient: Address) -> Result<i128, MarketError> {
        recipient.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let key = DataKey::ClaimableXlm(recipient.clone());
        let amount: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        if amount <= 0 {
            return Err(MarketError::NothingToClaim);
        }
        env.storage().persistent().set(&key, &0i128);
        bump_persistent(&env, &key);
        token::Client::new(&env, &cfg.xlm_token).transfer(
            &env.current_contract_address(),
            &recipient,
            &amount,
        );
        Ok(amount)
    }

    pub fn get_listing(env: Env, listing_id: u64) -> Option<Listing> {
        env.storage().persistent().get(&DataKey::Listing(listing_id))
    }

    pub fn get_bid(env: Env, bid_id: u64) -> Option<Bid> {
        env.storage().persistent().get(&DataKey::Bid(bid_id))
    }

    pub fn get_claimable_xlm(env: Env, addr: Address) -> i128 {
        env.storage()
            .persistent()
            .get(&DataKey::ClaimableXlm(addr))
            .unwrap_or(0)
    }

    // ------------------------------------------------------------------------
    // Internal Validation & Safe Settlement Helpers
    // ------------------------------------------------------------------------

    fn load_config(env: &Env) -> Result<MarketConfig, MarketError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(MarketError::NotInitialized)
    }

    fn validate_asset(
        env: &Env,
        asset: &AssetKind,
        expected_owner: Option<&Address>,
    ) -> Result<(), MarketError> {
        match asset {
            AssetKind::Nft(factory, col_id, tok_id) => {
                if let Some(exp) = expected_owner {
                    let owner: Option<Address> = env.invoke_contract(
                        factory,
                        &Symbol::new(env, "owner_of"),
                        vec![env, (*col_id).into_val(env), (*tok_id).into_val(env)],
                    );
                    if owner.as_ref() != Some(exp) {
                        return Err(MarketError::Unauthorized);
                    }
                }
                Ok(())
            }
            AssetKind::XlmDomain(registry, domain_id, expected_epoch) => {
                let rec: Option<DomainRecordView> = env.invoke_contract(
                    registry,
                    &Symbol::new(env, "get_domain_by_id"),
                    vec![env, domain_id.clone().into_val(env)],
                );
                let dom = rec.ok_or(MarketError::DomainNotFound)?;
                if dom.registration_epoch != *expected_epoch {
                    return Err(MarketError::DomainEpochMismatch);
                }
                let now = env.ledger().timestamp();
                if dom.expires_at < now.saturating_add(MIN_DOMAIN_EXPIRY_BUFFER_SECS) {
                    return Err(MarketError::DomainExpiryTooClose);
                }
                if let Some(exp) = expected_owner {
                    if dom.owner != *exp {
                        return Err(MarketError::Unauthorized);
                    }
                }
                Ok(())
            }
        }
    }

    fn compute_settlement(
        env: &Env,
        cfg: &MarketConfig,
        asset: &AssetKind,
        price_xlm: i128,
        fee_payer: &Address,
    ) -> (i128, i128, i128, Option<Address>) {
        let disc: u32 = env.invoke_contract(
            &cfg.fee_router,
            &Symbol::new(env, "get_discount_pct"),
            vec![env, fee_payer.clone().into_val(env)],
        );
        let proto_base = mul_div_floor(price_xlm, MARKETPLACE_FEE_BPS, 10_000);
        let proto_actual = mul_div_floor(proto_base, (100 - disc.min(35)) as i128, 100);

        let (royalty_amt, royalty_creator) = match asset {
            AssetKind::Nft(factory, col_id, _) => {
                let info: Option<(Address, u32)> = env.invoke_contract(
                    factory,
                    &Symbol::new(env, "get_royalty_info"),
                    vec![env, (*col_id).into_val(env)],
                );
                match info {
                    Some((creator, bps)) if bps > 0 => {
                        (mul_div_floor(price_xlm, bps as i128, 10_000), Some(creator))
                    }
                    _ => (0, None),
                }
            }
            AssetKind::XlmDomain(_, _, _) => (0, None),
        };

        let net_seller = price_xlm - proto_base - royalty_amt;
        (net_seller, proto_actual, royalty_amt, royalty_creator)
    }

    fn settle_payouts(
        env: &Env,
        cfg: &MarketConfig,
        seller: &Address,
        net_seller: i128,
        proto_fee: i128,
        royalty_amt: i128,
        royalty_creator: Option<Address>,
    ) {
        let self_addr = env.current_contract_address();
        if proto_fee > 0 {
            token::Client::new(env, &cfg.xlm_token).transfer(&self_addr, &cfg.fee_router, &proto_fee);
            env.invoke_contract::<Val>(
                &cfg.fee_router,
                &Symbol::new(env, "route_xlm"),
                vec![env, proto_fee.into_val(env), true.into_val(env)],
            );
        }
        if royalty_amt > 0 {
            if let Some(creator) = royalty_creator {
                Self::credit_claimable(env, &creator, royalty_amt);
            }
        }
        if net_seller > 0 {
            Self::safe_transfer_or_credit(env, &cfg.xlm_token, seller, net_seller);
        }
    }

    /// Uses `try_transfer` with automatic fallback to `claimable_xlm[to]` so deleted Classic accounts
    /// can NEVER permanently DoS secondary sales or `BidEscrow` refunds.
    fn safe_transfer_or_credit(env: &Env, xlm_token: &Address, to: &Address, amount: i128) {
        if amount <= 0 {
            return;
        }
        let xlm = token::Client::new(env, xlm_token);
        if xlm
            .try_transfer(&env.current_contract_address(), to, &amount)
            .is_err()
        {
            Self::credit_claimable(env, to, amount);
        }
    }

    fn credit_claimable(env: &Env, addr: &Address, amount: i128) {
        let key = DataKey::ClaimableXlm(addr.clone());
        let cur: i128 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &(cur + amount));
        bump_persistent(env, &key);
    }

    fn transfer_asset(env: &Env, asset: &AssetKind, from: &Address, to: &Address) {
        let self_addr = env.current_contract_address();
        match asset {
            AssetKind::Nft(factory, col_id, tok_id) => {
                let args: Vec<Val> = vec![
                    env,
                    self_addr.into_val(env),
                    from.clone().into_val(env),
                    to.clone().into_val(env),
                    (*col_id).into_val(env),
                    (*tok_id).into_val(env),
                ];
                env.invoke_contract::<Val>(factory, &Symbol::new(env, "transfer"), args);
            }
            AssetKind::XlmDomain(registry, domain_id, _) => {
                let args: Vec<Val> = vec![
                    env,
                    self_addr.into_val(env),
                    from.clone().into_val(env),
                    to.clone().into_val(env),
                    domain_id.clone().into_val(env),
                ];
                env.invoke_contract::<Val>(registry, &Symbol::new(env, "transfer"), args);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saturn_amm::SaturnAMM;
    use saturn_black_hole::BlackHole;
    use saturn_fee_router::{FeeRouter, FeeRouterClient};
    use saturn_governance::Governance;
    use saturn_math::{STROOP, YEAR_SECS};
    use saturn_nft_factory::{NFTFactory, NFTFactoryClient};
    use saturn_xlm_registry::{PriceData, XLMRegistry, XLMRegistryClient};
    use soroban_sdk::{
        testutils::{Address as _, EnvTestConfig, Ledger},
        token::StellarAssetClient,
    };

    #[contract]
    pub struct MockOracle;
    #[contractimpl]
    impl MockOracle {
        pub fn set_price(env: Env, price: i128, ts: u64) {
            env.storage()
                .instance()
                .set(&symbol_short!("p"), &PriceData { price, timestamp: ts });
        }
        pub fn lastprice(env: Env, _asset: Symbol) -> Option<PriceData> {
            env.storage().instance().get(&symbol_short!("p"))
        }
    }

    #[test]
    fn test_marketplace_min_net_seller_royalty_frontrun_and_domain_epoch_expiry() {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.mock_all_auths();
        env.cost_estimate().budget().reset_unlimited();
        env.ledger().with_mut(|l| l.timestamp = 1_770_000_000);

        let admin = Address::generate(&env);
        let foundation = Address::generate(&env);
        let xlm_id = env.register_stellar_asset_contract_v2(admin.clone()).address();
        let gov_id = env.register(Governance, ());
        let bh_id = env.register(BlackHole, ());
        let amm_id = env.register(SaturnAMM, ());
        let router_id = env.register(FeeRouter, ());
        let nft_id = env.register(NFTFactory, ());
        let oracle_id = env.register(MockOracle, ());
        let reg_id = env.register(XLMRegistry, ());
        let mkt_id = env.register(Marketplace, ());

        FeeRouterClient::new(&env, &router_id).initialize(&gov_id, &foundation, &xlm_id, &amm_id, &bh_id);
        let nft = NFTFactoryClient::new(&env, &nft_id);
        nft.initialize(&gov_id, &xlm_id, &router_id);
        MockOracleClient::new(&env, &oracle_id).set_price(&50_000_000_000_000i128, &1_770_000_000);
        let reg = XLMRegistryClient::new(&env, &reg_id);
        reg.initialize(&gov_id, &xlm_id, &None, &router_id, &amm_id, &oracle_id);
        let mkt = MarketplaceClient::new(&env, &mkt_id);
        mkt.initialize(&gov_id, &xlm_id, &router_id);

        let creator = Address::generate(&env);
        let seller = Address::generate(&env);
        let bidder = Address::generate(&env);
        StellarAssetClient::new(&env, &xlm_id).mint(&creator, &(500 * STROOP));
        StellarAssetClient::new(&env, &xlm_id).mint(&seller, &(500 * STROOP));
        StellarAssetClient::new(&env, &xlm_id).mint(&bidder, &(500 * STROOP));

        // 1. Test BidEscrow `min_net_seller_xlm` defeating pre-lock royalty-hike front-running!
        let col_id = nft.create_collection(
            &creator,
            &String::from_str(&env, "Voyager"),
            &String::from_str(&env, "VOY"),
            &String::from_str(&env, "ar://voyager/"),
            &10u64,
            &0i128,
            &200u32, // 2% royalty initially
            &0i128,
        );
        let (tok_id, _, _) = nft.mint(&seller, &col_id);
        nft.approve(&seller, &Some(mkt_id.clone()), &col_id, &tok_id);

        let asset = AssetKind::Nft(nft_id.clone(), col_id, tok_id);
        let bid_id = mkt.place_bid(&bidder, &asset, &(100 * STROOP));

        // Malicious unlocked creator front-runs by hiking royalty from 2% -> 10%!
        nft.update_collection(&col_id, &String::from_str(&env, "ar://voyager/"), &1_000u32);

        // Seller signed `min_net_seller_xlm = 96 XLM` (expecting 2% market + 2% royalty = 96 XLM net)
        // With 10% royalty, net is only 88 XLM => accept_bid MUST revert!
        assert_eq!(
            mkt.try_accept_bid(&seller, &bid_id, &(96 * STROOP)),
            Err(Ok(MarketError::MinNetSellerNotMet))
        );
        // Accepting with updated floor `88 XLM` succeeds and credits 10 XLM royalty to pull vault!
        let net = mkt.accept_bid(&seller, &bid_id, &(88 * STROOP));
        assert_eq!(net, 88 * STROOP);
        assert_eq!(mkt.get_claimable_xlm(&creator), 10 * STROOP);
        assert_eq!(nft.owner_of(&col_id, &tok_id), Some(bidder.clone()));

        // 2. Test `.xlm` domain listing >= 7d expiry guard & `expected_epoch` invalidation
        let label = String::from_str(&env, "titanx");
        let rec = reg.register(&seller, &label, &1, &false);
        reg.approve(&seller, &Some(mkt_id.clone()), &rec.token_id);

        let dom_asset = AssetKind::XlmDomain(reg_id.clone(), rec.token_id.clone(), rec.registration_epoch);
        let list_id = mkt.create_listing(&seller, &dom_asset, &(50 * STROOP));

        // Advance to 5 days before expiry (< 7d required buffer) -> buy_listing MUST reject!
        env.ledger()
            .with_mut(|l| l.timestamp = rec.expires_at - 5 * DAY_SECS);
        assert_eq!(
            mkt.try_buy_listing(&bidder, &list_id),
            Err(Ok(MarketError::DomainExpiryTooClose))
        );

        // Advance past expiry + 30d grace, bidder re-registers (epoch becomes 2) -> stale listing rejects with DomainEpochMismatch!
        env.ledger()
            .with_mut(|l| l.timestamp = rec.expires_at + 31 * DAY_SECS);
        MockOracleClient::new(&env, &oracle_id)
            .set_price(&50_000_000_000_000i128, &env.ledger().timestamp());
        let rec2 = reg.register(&bidder, &label, &1, &false);
        assert_eq!(rec2.registration_epoch, 2);
        assert_eq!(
            mkt.try_buy_listing(&bidder, &list_id),
            Err(Ok(MarketError::DomainEpochMismatch))
        );
        let _ = YEAR_SECS;
    }
}
