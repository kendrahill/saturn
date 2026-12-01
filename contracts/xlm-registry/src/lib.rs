#![no_std]

//! Saturn `.xlm` Domain Registry (SEP-50 NFTs with Bidirectional Reverse Resolution).
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Strict RFC-1123 ASCII & anti-Punycode validation:
//!   `3..=32` bytes in `[a-z0-9-]`, no leading/trailing `-`, `bytes[2..4] != b"--"` (blocks `xn--`).
//! - Annual USD tiers (`3c=$80, 4c=$40, 5c=$20, 6..=32c=$10`), multi-year discounts (`0..=25%`),
//!   and multiplicative `20%` STRN discount (up to `40%` total savings on 10yr).
//! - Reflector `XLM/USD` (`decimals = 14`, `max_staleness = 900s`, `price > 0`) +
//!   `SaturnAMM.get_twap_30m(STRN/XLM)` two-leg USD->STRN pricing.
//! - `DomainRecord` resolver payload capped at `<= 512 bytes`.
//! - Tracks `registration_epoch: u64`: increments on post-30d-grace re-registration & clears
//!   stale SEP-50 approvals/records so Marketplace listings/BidEscrow offers auto-invalidate.
//! - Expiry transfer lock: `transfer()` reverts whenever `now >= expires_at` (grace period = renew only).
//! - Live bidirectional check (`Domain(ReverseRecord(addr)).owner == addr && now < expires_at`)
//!   enforced on BOTH `resolve_reverse()` and `has_active_primary()` (`+5%` fee discount).

use saturn_math::{
    mul_div_ceil, mul_div_floor, DAY_SECS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD,
    PERSISTENT_BUMP_AMOUNT, PERSISTENT_LIFETIME_THRESHOLD, SCALE_18, STROOP, YEAR_SECS,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, Bytes,
    BytesN, Env, IntoVal, String, Symbol, Val, Vec,
};

pub const MAX_RECORD_PAYLOAD_BYTES: u32 = 512;
pub const GRACE_PERIOD_SECS: u64 = 30 * DAY_SECS;
pub const ORACLE_MAX_STALENESS_SECS: u64 = 900;
/// Reflector XLM/USD price decimals = 14 (10^14).
pub const REFLECTOR_SCALE: i128 = 100_000_000_000_000;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum RegistryError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InvalidDomainLabel = 3,
    InvalidDuration = 4,
    DomainTaken = 5,
    DomainNotFound = 6,
    DomainExpired = 7,
    GracePeriodExpired = 8,
    Unauthorized = 9,
    PayloadTooLarge = 10,
    OracleStaleOrInvalid = 11,
    StrnNotConfigured = 12,
    TwapUnavailable = 13,
}

/// Reflector SEP-40 style price record returned by `lastprice`.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryConfig {
    pub governance: Address,
    pub xlm_token: Address,
    pub strn_token: Option<Address>,
    pub fee_router: Address,
    pub saturn_amm: Address,
    pub reflector_oracle: Address,
    pub xlm_asset_symbol: Symbol,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DomainRecord {
    pub label: String,
    pub token_id: BytesN<32>,
    pub owner: Address,
    pub resolved_address: Address,
    pub text_payload: Bytes, // <= 512 bytes
    pub expires_at: u64,
    pub registration_epoch: u64,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    Domain(BytesN<32>),
    Approval(BytesN<32>),
    ReverseRecord(Address),
    OwnerCount(Address),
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

/// Strict RFC-1123 ASCII & anti-Punycode validator (`3..=32` bytes in `[a-z0-9-]`,
/// no leading/trailing `-`, `bytes[2..4] != b"--"` blocking `xn--*` homoglyphs).
pub fn validate_label(label: &String) -> Result<(u32, [u8; 32]), RegistryError> {
    let len = label.len() as usize;
    if !(3..=32).contains(&len) {
        return Err(RegistryError::InvalidDomainLabel);
    }
    let mut buf = [0u8; 32];
    label.copy_into_slice(&mut buf[..len]);

    if buf[0] == b'-' || buf[len - 1] == b'-' {
        return Err(RegistryError::InvalidDomainLabel);
    }
    // Block all IDNA Punycode prefixes (`xn--`, `bq--`, etc.)
    if len >= 4 && buf[2] == b'-' && buf[3] == b'-' {
        return Err(RegistryError::InvalidDomainLabel);
    }
    for &b in &buf[..len] {
        let ok = b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        if !ok {
            return Err(RegistryError::InvalidDomainLabel);
        }
    }
    // Reserve core protocol system names
    let slice = &buf[..len];
    if slice == b"saturn" || slice == b"strn" || slice == b"admin" || slice == b"root" || slice == b"xlm" {
        return Err(RegistryError::InvalidDomainLabel);
    }
    Ok((len as u32, buf))
}

fn label_token_id(env: &Env, buf: &[u8], len: u32) -> BytesN<32> {
    let bytes = Bytes::from_slice(env, &buf[..(len as usize)]);
    env.crypto().sha256(&bytes).into()
}

/// Annual base USD price (in USD cents * 100 = 10^-4 USD? No, exact integer USD cents: $80 = 8000 cents).
fn base_annual_usd_cents(len: u32) -> i128 {
    match len {
        3 => 8_000, // $80/yr
        4 => 4_000, // $40/yr
        5 => 2_000, // $20/yr
        _ => 1_000, // $10/yr (6-32 chars)
    }
}

/// Multi-year discount in bps (`0..=2500`).
fn multi_year_discount_bps(years: u32) -> i128 {
    match years {
        1 => 0,
        2 => 500,    // 5%
        3 => 1_000,  // 10%
        4 => 1_250,  // 12.5%
        5 => 1_500,  // 15%
        6..=9 => 2_000, // 20%
        10 => 2_500, // 25%
        _ => 0,
    }
}

#[contract]
pub struct XLMRegistry;

#[contractimpl]
impl XLMRegistry {
    #[allow(clippy::too_many_arguments)]
    pub fn initialize(
        env: Env,
        governance: Address,
        xlm_token: Address,
        strn_token: Option<Address>,
        fee_router: Address,
        saturn_amm: Address,
        reflector_oracle: Address,
    ) -> Result<(), RegistryError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(RegistryError::AlreadyInitialized);
        }
        let cfg = RegistryConfig {
            governance,
            xlm_token,
            strn_token,
            fee_router,
            saturn_amm,
            reflector_oracle,
            xlm_asset_symbol: symbol_short!("XLM"),
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        bump_instance(&env);
        Ok(())
    }

    pub fn set_strn_token(env: Env, strn_token: Address) -> Result<(), RegistryError> {
        bump_instance(&env);
        let mut cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        cfg.strn_token = Some(strn_token);
        env.storage().instance().set(&DataKey::Config, &cfg);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), RegistryError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Pricing Quotes (Reflector XLM/USD + SaturnAMM 30m STRN/XLM TWAP)
    // ------------------------------------------------------------------------

    /// Quotes registration/renewal price in `(xlm_stroops, strn_stroops)` for `label` and `years` (`1..=10`).
    pub fn quote_price(
        env: Env,
        label: String,
        years: u32,
        buyer: Option<Address>,
    ) -> Result<(i128, i128), RegistryError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let (len, _) = validate_label(&label)?;
        if !(1..=10).contains(&years) {
            return Err(RegistryError::InvalidDuration);
        }
        let xlm_usd_14 = Self::fetch_xlm_usd_14(&env, &cfg)?;
        let disc_pct = match buyer {
            Some(ref u) => Self::query_discount_pct(&env, &cfg.fee_router, u),
            None => 0,
        };
        let xlm_stroops = Self::compute_xlm_price(len, years, xlm_usd_14, disc_pct);
        let strn_stroops = match &cfg.strn_token {
            Some(strn_addr) => {
                // Multiplicative 20% STRN discount on top of multi-year & holder discounts
                let xlm_equiv_for_strn = mul_div_floor(xlm_stroops, 80, 100);
                let twap_18: i128 = env.invoke_contract(
                    &cfg.saturn_amm,
                    &Symbol::new(&env, "get_twap_30m"),
                    vec![&env, strn_addr.clone().into_val(&env)],
                );
                if twap_18 > 0 {
                    mul_div_ceil(xlm_equiv_for_strn, SCALE_18, twap_18)
                } else {
                    0
                }
            }
            None => 0,
        };
        Ok((xlm_stroops, strn_stroops))
    }

    // ------------------------------------------------------------------------
    // Registration, Renewal & Resolver Records
    // ------------------------------------------------------------------------

    /// Registers a `.xlm` domain (or re-registers after the 30-day grace period, incrementing
    /// `registration_epoch` and clearing stale SEP-50 approvals & text records).
    pub fn register(
        env: Env,
        buyer: Address,
        label: String,
        years: u32,
        pay_in_strn: bool,
    ) -> Result<DomainRecord, RegistryError> {
        buyer.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let (len, buf) = validate_label(&label)?;
        if !(1..=10).contains(&years) {
            return Err(RegistryError::InvalidDuration);
        }

        let token_id = label_token_id(&env, &buf, len);
        let dkey = DataKey::Domain(token_id.clone());
        let now = env.ledger().timestamp();

        let next_epoch = if let Some(existing) =
            env.storage().persistent().get::<DataKey, DomainRecord>(&dkey)
        {
            // Blocked until full expiry + 30-day grace period has elapsed
            if now < existing.expires_at.saturating_add(GRACE_PERIOD_SECS) {
                return Err(RegistryError::DomainTaken);
            }
            // Clear stale SEP-50 approval & decrement previous owner count
            env.storage()
                .persistent()
                .remove(&DataKey::Approval(token_id.clone()));
            Self::dec_owner_count(&env, &existing.owner);
            existing.registration_epoch.saturating_add(1)
        } else {
            1u64
        };

        Self::collect_payment(&env, &cfg, &buyer, len, years, pay_in_strn)?;

        let expires_at = now.saturating_add((years as u64).saturating_mul(YEAR_SECS));
        let rec = DomainRecord {
            label: label.clone(),
            token_id: token_id.clone(),
            owner: buyer.clone(),
            resolved_address: buyer.clone(),
            text_payload: Bytes::new(&env),
            expires_at,
            registration_epoch: next_epoch,
        };
        env.storage().persistent().set(&dkey, &rec);
        bump_persistent(&env, &dkey);
        Self::inc_owner_count(&env, &buyer);

        env.events().publish(
            (symbol_short!("xlm_reg"), symbol_short!("mint")),
            (label, buyer, expires_at, next_epoch),
        );
        Ok(rec)
    }

    /// Renews a domain during active lifetime OR during the 30-day post-expiry grace period.
    pub fn renew(
        env: Env,
        payer: Address,
        label: String,
        years: u32,
        pay_in_strn: bool,
    ) -> Result<u64, RegistryError> {
        payer.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        let (len, buf) = validate_label(&label)?;
        if !(1..=10).contains(&years) {
            return Err(RegistryError::InvalidDuration);
        }

        let token_id = label_token_id(&env, &buf, len);
        let dkey = DataKey::Domain(token_id);
        let mut rec: DomainRecord = env
            .storage()
            .persistent()
            .get(&dkey)
            .ok_or(RegistryError::DomainNotFound)?;

        let now = env.ledger().timestamp();
        if now >= rec.expires_at.saturating_add(GRACE_PERIOD_SECS) {
            return Err(RegistryError::GracePeriodExpired);
        }
        // Only owner can renew during grace period
        if now >= rec.expires_at && payer != rec.owner {
            return Err(RegistryError::Unauthorized);
        }

        Self::collect_payment(&env, &cfg, &payer, len, years, pay_in_strn)?;

        let base = rec.expires_at.max(now);
        rec.expires_at = base.saturating_add((years as u64).saturating_mul(YEAR_SECS));
        env.storage().persistent().set(&dkey, &rec);
        bump_persistent(&env, &dkey);

        env.events().publish(
            (symbol_short!("xlm_reg"), symbol_short!("renew")),
            (label, rec.expires_at),
        );
        Ok(rec.expires_at)
    }

    /// Updates forward resolution address & optional resolver payload (`<= 512 bytes`).
    pub fn set_records(
        env: Env,
        owner: Address,
        label: String,
        resolved_address: Address,
        text_payload: Bytes,
    ) -> Result<(), RegistryError> {
        owner.require_auth();
        bump_instance(&env);
        if text_payload.len() > MAX_RECORD_PAYLOAD_BYTES {
            return Err(RegistryError::PayloadTooLarge);
        }
        let (len, buf) = validate_label(&label)?;
        let token_id = label_token_id(&env, &buf, len);
        let dkey = DataKey::Domain(token_id);
        let mut rec: DomainRecord = env
            .storage()
            .persistent()
            .get(&dkey)
            .ok_or(RegistryError::DomainNotFound)?;
        if rec.owner != owner {
            return Err(RegistryError::Unauthorized);
        }
        if env.ledger().timestamp() >= rec.expires_at {
            return Err(RegistryError::DomainExpired);
        }

        rec.resolved_address = resolved_address;
        rec.text_payload = text_payload;
        env.storage().persistent().set(&dkey, &rec);
        bump_persistent(&env, &dkey);
        Ok(())
    }

    /// Sets `owner`'s primary reverse-resolution `.xlm` domain (requires active ownership).
    pub fn set_primary_domain(env: Env, owner: Address, label: String) -> Result<(), RegistryError> {
        owner.require_auth();
        bump_instance(&env);
        let (len, buf) = validate_label(&label)?;
        let token_id = label_token_id(&env, &buf, len);
        let dkey = DataKey::Domain(token_id.clone());
        let rec: DomainRecord = env
            .storage()
            .persistent()
            .get(&dkey)
            .ok_or(RegistryError::DomainNotFound)?;
        if rec.owner != owner {
            return Err(RegistryError::Unauthorized);
        }
        if env.ledger().timestamp() >= rec.expires_at {
            return Err(RegistryError::DomainExpired);
        }

        let rkey = DataKey::ReverseRecord(owner);
        env.storage().persistent().set(&rkey, &token_id);
        bump_persistent(&env, &rkey);
        Ok(())
    }

    // ------------------------------------------------------------------------
    // SEP-50 NFT Transfers & Approvals (With Expiry Transfer Lock)
    // ------------------------------------------------------------------------

    pub fn approve(
        env: Env,
        owner: Address,
        spender: Option<Address>,
        token_id: BytesN<32>,
    ) -> Result<(), RegistryError> {
        owner.require_auth();
        bump_instance(&env);
        let rec: DomainRecord = env
            .storage()
            .persistent()
            .get(&DataKey::Domain(token_id.clone()))
            .ok_or(RegistryError::DomainNotFound)?;
        if rec.owner != owner {
            return Err(RegistryError::Unauthorized);
        }
        if env.ledger().timestamp() >= rec.expires_at {
            return Err(RegistryError::DomainExpired);
        }

        let akey = DataKey::Approval(token_id);
        match spender {
            Some(s) => {
                env.storage().persistent().set(&akey, &s);
                bump_persistent(&env, &akey);
            }
            None => env.storage().persistent().remove(&akey),
        }
        Ok(())
    }

    /// SEP-50 transfer: strictly reverts whenever `now >= expires_at` (grace period = renew only).
    pub fn transfer(
        env: Env,
        spender: Address,
        from: Address,
        to: Address,
        token_id: BytesN<32>,
    ) -> Result<(), RegistryError> {
        spender.require_auth();
        bump_instance(&env);
        let dkey = DataKey::Domain(token_id.clone());
        let mut rec: DomainRecord = env
            .storage()
            .persistent()
            .get(&dkey)
            .ok_or(RegistryError::DomainNotFound)?;

        if env.ledger().timestamp() >= rec.expires_at {
            return Err(RegistryError::DomainExpired);
        }
        if rec.owner != from {
            return Err(RegistryError::Unauthorized);
        }
        if spender != from {
            let approved: Option<Address> = env
                .storage()
                .persistent()
                .get(&DataKey::Approval(token_id.clone()));
            if approved != Some(spender) {
                return Err(RegistryError::Unauthorized);
            }
        }

        // Clear approval on transfer and update owner
        env.storage()
            .persistent()
            .remove(&DataKey::Approval(token_id.clone()));
        Self::dec_owner_count(&env, &from);
        Self::inc_owner_count(&env, &to);

        rec.owner = to.clone();
        env.storage().persistent().set(&dkey, &rec);
        bump_persistent(&env, &dkey);

        env.events().publish(
            (symbol_short!("xlm_reg"), symbol_short!("xfer")),
            (token_id, from, to),
        );
        Ok(())
    }

    // ------------------------------------------------------------------------
    // Live Bidirectional Resolution & Read Getters
    // ------------------------------------------------------------------------

    /// Live bidirectional reverse resolution: returns `Some(label)` ONLY IF
    /// `Domain(ReverseRecord(addr)).owner == addr && now < expires_at`.
    pub fn resolve_reverse(env: Env, addr: Address) -> Option<String> {
        let token_id: BytesN<32> = env.storage().persistent().get(&DataKey::ReverseRecord(addr.clone()))?;
        let rec: DomainRecord = env.storage().persistent().get(&DataKey::Domain(token_id))?;
        if rec.owner == addr && env.ledger().timestamp() < rec.expires_at {
            Some(rec.label)
        } else {
            None
        }
    }

    /// Live `+5%` fee discount eligibility check used by `FeeRouter.get_discount_pct()`.
    pub fn has_active_primary(env: Env, addr: Address) -> bool {
        Self::resolve_reverse(env, addr).is_some()
    }

    pub fn resolve_forward(env: Env, label: String) -> Option<Address> {
        let (len, buf) = validate_label(&label).ok()?;
        let token_id = label_token_id(&env, &buf, len);
        let rec: DomainRecord = env.storage().persistent().get(&DataKey::Domain(token_id))?;
        if env.ledger().timestamp() < rec.expires_at {
            Some(rec.resolved_address)
        } else {
            None
        }
    }

    pub fn get_domain(env: Env, label: String) -> Option<DomainRecord> {
        let (len, buf) = validate_label(&label).ok()?;
        let token_id = label_token_id(&env, &buf, len);
        let dkey = DataKey::Domain(token_id);
        let res = env.storage().persistent().get(&dkey);
        if res.is_some() {
            bump_persistent(&env, &dkey);
        }
        res
    }

    pub fn get_domain_by_id(env: Env, token_id: BytesN<32>) -> Option<DomainRecord> {
        let dkey = DataKey::Domain(token_id);
        let res = env.storage().persistent().get(&dkey);
        if res.is_some() {
            bump_persistent(&env, &dkey);
        }
        res
    }

    pub fn owner_of(env: Env, token_id: BytesN<32>) -> Option<Address> {
        let rec: DomainRecord = env.storage().persistent().get(&DataKey::Domain(token_id))?;
        if env.ledger().timestamp() < rec.expires_at {
            Some(rec.owner)
        } else {
            None
        }
    }

    pub fn get_approved(env: Env, token_id: BytesN<32>) -> Option<Address> {
        env.storage().persistent().get(&DataKey::Approval(token_id))
    }

    pub fn balance_of(env: Env, owner: Address) -> u32 {
        env.storage()
            .persistent()
            .get(&DataKey::OwnerCount(owner))
            .unwrap_or(0)
    }

    // ------------------------------------------------------------------------
    // Internal Pricing & Settlement Helpers
    // ------------------------------------------------------------------------

    fn load_config(env: &Env) -> Result<RegistryConfig, RegistryError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(RegistryError::NotInitialized)
    }

    fn fetch_xlm_usd_14(env: &Env, cfg: &RegistryConfig) -> Result<i128, RegistryError> {
        let args: Vec<Val> = vec![env, cfg.xlm_asset_symbol.clone().into_val(env)];
        let data: Option<PriceData> =
            env.invoke_contract(&cfg.reflector_oracle, &Symbol::new(env, "lastprice"), args);
        let pd = data.ok_or(RegistryError::OracleStaleOrInvalid)?;
        let now = env.ledger().timestamp();
        if pd.price <= 0 || now.saturating_sub(pd.timestamp) > ORACLE_MAX_STALENESS_SECS {
            return Err(RegistryError::OracleStaleOrInvalid);
        }
        Ok(pd.price)
    }

    fn query_discount_pct(env: &Env, fee_router: &Address, user: &Address) -> u32 {
        // Strictly acyclic: query STRN SP tier from FeeRouter and check local `.xlm` primary domain directly
        let args: Vec<Val> = vec![env, user.clone().into_val(env)];
        let sp_disc: u32 =
            env.invoke_contract(fee_router, &Symbol::new(env, "get_sp_discount_pct"), args);
        let xlm_disc = if Self::has_active_primary(env.clone(), user.clone()) {
            5
        } else {
            0
        };
        (sp_disc + xlm_disc).min(35)
    }

    fn compute_xlm_price(len: u32, years: u32, xlm_usd_14: i128, holder_disc_pct: u32) -> i128 {
        let gross_cents = base_annual_usd_cents(len) * (years as i128);
        let multi_disc_bps = multi_year_discount_bps(years);
        let after_multi_cents = mul_div_floor(gross_cents, 10_000 - multi_disc_bps, 10_000);
        let after_holder_cents =
            mul_div_floor(after_multi_cents, (100 - holder_disc_pct.min(35)) as i128, 100);
        // USD cents -> USD scaled by 10^14 = cents * 10^12; divide by xlm_usd_14 and multiply by STROOP (10^7)
        // xlm_stroops = ceil(after_holder_cents * 10^12 * 10^7 / xlm_usd_14)
        let num_scale = (REFLECTOR_SCALE / 100) * STROOP; // 10^19
        mul_div_ceil(after_holder_cents, num_scale, xlm_usd_14)
    }

    fn collect_payment(
        env: &Env,
        cfg: &RegistryConfig,
        payer: &Address,
        len: u32,
        years: u32,
        pay_in_strn: bool,
    ) -> Result<(), RegistryError> {
        let xlm_usd_14 = Self::fetch_xlm_usd_14(env, cfg)?;
        let disc_pct = Self::query_discount_pct(env, &cfg.fee_router, payer);
        let xlm_stroops = Self::compute_xlm_price(len, years, xlm_usd_14, disc_pct);

        if pay_in_strn {
            let strn_addr = cfg
                .strn_token
                .clone()
                .ok_or(RegistryError::StrnNotConfigured)?;
            let twap_18: i128 = env.invoke_contract(
                &cfg.saturn_amm,
                &Symbol::new(env, "get_twap_30m"),
                vec![env, strn_addr.clone().into_val(env)],
            );
            if twap_18 <= 0 {
                return Err(RegistryError::TwapUnavailable);
            }
            // Additional multiplicative 20% discount for paying in STRN
            let xlm_equiv = mul_div_floor(xlm_stroops, 80, 100);
            let strn_amount = mul_div_ceil(xlm_equiv, SCALE_18, twap_18);
            if strn_amount > 0 {
                token::Client::new(env, &strn_addr).transfer(payer, &cfg.fee_router, &strn_amount);
                env.invoke_contract::<Val>(
                    &cfg.fee_router,
                    &Symbol::new(env, "route_strn"),
                    vec![env, strn_amount.into_val(env)],
                );
            }
        } else if xlm_stroops > 0 {
            token::Client::new(env, &cfg.xlm_token).transfer(payer, &cfg.fee_router, &xlm_stroops);
            // Non-SaturnAMM caller => allow opportunistic self-driving buyback flush
            env.invoke_contract::<Val>(
                &cfg.fee_router,
                &Symbol::new(env, "route_xlm"),
                vec![env, xlm_stroops.into_val(env), true.into_val(env)],
            );
        }
        Ok(())
    }

    fn inc_owner_count(env: &Env, owner: &Address) {
        let key = DataKey::OwnerCount(owner.clone());
        let cur: u32 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &(cur + 1));
        bump_persistent(env, &key);
    }

    fn dec_owner_count(env: &Env, owner: &Address) {
        let key = DataKey::OwnerCount(owner.clone());
        let cur: u32 = env.storage().persistent().get(&key).unwrap_or(0);
        env.storage().persistent().set(&key, &cur.saturating_sub(1));
        bump_persistent(env, &key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saturn_black_hole::BlackHole;
    use saturn_fee_router::{FeeRouter, FeeRouterClient};
    use saturn_governance::Governance;
    use saturn_amm::SaturnAMM;
    use soroban_sdk::{
        testutils::{Address as _, EnvTestConfig, Ledger},
        token::StellarAssetClient,
    };

    #[contract]
    pub struct MockReflector;

    #[contractimpl]
    impl MockReflector {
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
    fn test_xlm_registry_punycode_epoch_expiry_and_live_reverse_discount() {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.mock_all_auths();
        env.ledger().with_mut(|l| l.timestamp = 1_770_000_000);

        let admin = Address::generate(&env);
        let foundation = Address::generate(&env);
        let xlm_sac = env.register_stellar_asset_contract_v2(admin.clone());
        let xlm_id = xlm_sac.address();
        let gov_id = env.register(Governance, ());
        let bh_id = env.register(BlackHole, ());
        let amm_id = env.register(SaturnAMM, ());
        let router_id = env.register(FeeRouter, ());
        let oracle_id = env.register(MockReflector, ());
        let reg_id = env.register(XLMRegistry, ());

        FeeRouterClient::new(&env, &router_id).initialize(
            &gov_id,
            &foundation,
            &xlm_id,
            &amm_id,
            &bh_id,
        );
        FeeRouterClient::new(&env, &router_id).set_xlm_registry(&foundation, &reg_id);

        // XLM = $0.50 (50_000_000_000_000 at 14 decimals)
        MockReflectorClient::new(&env, &oracle_id).set_price(&50_000_000_000_000i128, &1_770_000_000);

        let reg = XLMRegistryClient::new(&env, &reg_id);
        reg.initialize(&gov_id, &xlm_id, &None, &router_id, &amm_id, &oracle_id);

        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        let spender = Address::generate(&env);
        StellarAssetClient::new(&env, &xlm_id).mint(&alice, &(5_000 * STROOP));
        StellarAssetClient::new(&env, &xlm_id).mint(&bob, &(5_000 * STROOP));

        // 1. Anti-Punycode & RFC-1123 validation
        assert_eq!(
            reg.try_register(&alice, &String::from_str(&env, "xn--saturn"), &1, &false),
            Err(Ok(RegistryError::InvalidDomainLabel))
        );
        assert_eq!(
            reg.try_register(&alice, &String::from_str(&env, "-bad"), &1, &false),
            Err(Ok(RegistryError::InvalidDomainLabel))
        );
        assert_eq!(
            reg.try_register(&alice, &String::from_str(&env, "ab"), &1, &false),
            Err(Ok(RegistryError::InvalidDomainLabel))
        );
        assert_eq!(
            reg.try_register(&alice, &String::from_str(&env, "UPPER"), &1, &false),
            Err(Ok(RegistryError::InvalidDomainLabel))
        );

        // 2. Register 6-char domain ($10 / $0.50 = 20 XLM) & set primary reverse record
        let label = String::from_str(&env, "nebula");
        let rec = reg.register(&alice, &label, &1, &false);
        assert_eq!(rec.registration_epoch, 1);
        reg.set_primary_domain(&alice, &label);
        assert!(reg.has_active_primary(&alice));
        assert_eq!(
            FeeRouterClient::new(&env, &router_id).get_discount_pct(&alice),
            5,
            "+5% discount active with live primary .xlm domain"
        );

        // 3. Enforce <= 512 byte DomainRecord payload limit
        let big_payload = Bytes::from_slice(&env, &[b'a'; 513]);
        assert_eq!(
            reg.try_set_records(&alice, &label, &alice, &big_payload),
            Err(Ok(RegistryError::PayloadTooLarge))
        );

        // Approve spender before expiry
        reg.approve(&alice, &Some(spender.clone()), &rec.token_id);
        assert_eq!(reg.get_approved(&rec.token_id), Some(spender.clone()));

        // 4. Advance past 1-year expiry (inside 30-day grace period):
        //    - transfer() MUST revert with DomainExpired
        //    - live reverse check MUST immediately revoke +5% discount!
        env.ledger().with_mut(|l| l.timestamp += YEAR_SECS + 10);
        assert_eq!(
            reg.try_transfer(&alice, &alice, &bob, &rec.token_id),
            Err(Ok(RegistryError::DomainExpired))
        );
        assert!(!reg.has_active_primary(&alice));
        assert_eq!(
            FeeRouterClient::new(&env, &router_id).get_discount_pct(&alice),
            0,
            "Expired .xlm domain must revoke +5% discount immediately"
        );

        // 5. Advance past 30-day grace period: Bob re-registers -> epoch increments to 2 & stale approval cleared!
        env.ledger().with_mut(|l| l.timestamp += GRACE_PERIOD_SECS);
        MockReflectorClient::new(&env, &oracle_id)
            .set_price(&50_000_000_000_000i128, &env.ledger().timestamp());
        let rec2 = reg.register(&bob, &label, &1, &false);
        assert_eq!(rec2.registration_epoch, 2);
        assert_eq!(rec2.owner, bob);
        assert_eq!(
            reg.get_approved(&rec2.token_id),
            None,
            "Stale SEP-50 approval must be cleared on re-registration"
        );
    }
}
