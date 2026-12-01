#![no_std]

//! Saturn AirdropHub — Chunked Multisend (`<= 25` recipients) & Merkle-Root Airdrop Inbox.
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Direct `multisend()` capped strictly at `<= 25` recipients per Soroban tx.
//! - Fee schedule: `0.05 XLM` / recipient (`20 XLM` min, `100 XLM` max cap on Merkle Inbox drops),
//!   minus eligible holder discount -> `FeeRouter.route_xlm(fee, true)`.
//! - Merkle Inbox enforces `claims_processed < paid_recipient_cap` unless the `100 XLM` max cap
//!   was paid (`unlimited_claims = true`).
//! - Optional creator clawback strictly enforces `clawback_after >= created_at + 90 days`.

use saturn_math::{
    mul_div_floor, DAY_SECS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD,
    PERSISTENT_BUMP_AMOUNT, PERSISTENT_LIFETIME_THRESHOLD,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec,
    xdr::ToXdr, Address, Bytes, BytesN, Env, IntoVal, Symbol, Val, Vec,
};

pub const MAX_MULTISEND_BATCH: u32 = 25;
pub const FEE_PER_RECIPIENT_STROOPS: i128 = 500_000; // 0.05 XLM
pub const MIN_AIRDROP_FEE_STROOPS: i128 = 200_000_000; // 20 XLM
pub const MAX_MERKLE_FEE_STROOPS: i128 = 1_000_000_000; // 100 XLM (unlocks unlimited claims)
pub const UNLIMITED_CAP_THRESHOLD: u32 = 2_000; // 2,000 * 0.05 = 100 XLM
pub const MIN_CLAWBACK_DELAY_SECS: u64 = 90 * DAY_SECS; // 90 days

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum AirdropError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    EmptyRecipients = 3,
    BatchTooLarge = 4,
    InvalidAmount = 5,
    InvalidClawbackDelay = 6,
    CampaignNotFound = 7,
    AlreadyClaimed = 8,
    RecipientCapReached = 9,
    InvalidMerkleProof = 10,
    InsufficientCampaignBalance = 11,
    ClawbackNotAllowed = 12,
    ClawbackNotReached = 13,
    Unauthorized = 14,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MultisendItem {
    pub recipient: Address,
    pub amount: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AirdropConfig {
    pub governance: Address,
    pub xlm_token: Address,
    pub fee_router: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MerkleCampaign {
    pub id: u64,
    pub creator: Address,
    pub token: Address,
    pub merkle_root: BytesN<32>,
    pub total_tokens: i128,
    pub tokens_claimed: i128,
    pub paid_recipient_cap: u32,
    pub unlimited_claims: bool,
    pub claims_processed: u32,
    pub created_at: u64,
    /// `0` = no clawback; otherwise `>= created_at + 90 days`.
    pub clawback_after: u64,
    pub clawed_back: bool,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    NextCampaignId,
    Campaign(u64),
    Claimed(u64, u32), // (campaign_id, leaf_index)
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

/// Computes canonical SHA-256 leaf hash: `sha256(campaign_id_be || index_be || claimant_xdr || amount_be)`.
pub fn compute_leaf_hash(
    env: &Env,
    campaign_id: u64,
    index: u32,
    claimant: &Address,
    amount: i128,
) -> BytesN<32> {
    let mut payload = Bytes::new(env);
    payload.append(&Bytes::from_slice(env, &campaign_id.to_be_bytes()));
    payload.append(&Bytes::from_slice(env, &index.to_be_bytes()));
    payload.append(&claimant.clone().to_xdr(env));
    payload.append(&Bytes::from_slice(env, &amount.to_be_bytes()));
    env.crypto().sha256(&payload).into()
}

/// Verifies sorted-pair SHA-256 Merkle proof against `root`.
pub fn verify_merkle_proof(
    env: &Env,
    leaf: BytesN<32>,
    proof: &Vec<BytesN<32>>,
    root: &BytesN<32>,
) -> bool {
    let mut cur = leaf;
    for i in 0..proof.len() {
        let sib = proof.get(i).unwrap();
        let cur_arr = cur.to_array();
        let sib_arr = sib.to_array();
        let mut combined = [0u8; 64];
        if cur_arr <= sib_arr {
            combined[..32].copy_from_slice(&cur_arr);
            combined[32..].copy_from_slice(&sib_arr);
        } else {
            combined[..32].copy_from_slice(&sib_arr);
            combined[32..].copy_from_slice(&cur_arr);
        }
        cur = env.crypto().sha256(&Bytes::from_slice(env, &combined)).into();
    }
    cur == *root
}

#[contract]
pub struct AirdropHub;

#[contractimpl]
impl AirdropHub {
    pub fn initialize(
        env: Env,
        governance: Address,
        xlm_token: Address,
        fee_router: Address,
    ) -> Result<(), AirdropError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(AirdropError::AlreadyInitialized);
        }
        let cfg = AirdropConfig {
            governance,
            xlm_token,
            fee_router,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        env.storage().instance().set(&DataKey::NextCampaignId, &1u64);
        bump_instance(&env);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), AirdropError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    /// Direct SEP-41 multisend capped strictly at `<= 25` recipients per Soroban transaction.
    pub fn multisend(
        env: Env,
        sender: Address,
        token_addr: Address,
        items: Vec<MultisendItem>,
    ) -> Result<i128, AirdropError> {
        sender.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        let count = items.len();
        if count == 0 {
            return Err(AirdropError::EmptyRecipients);
        }
        if count > MAX_MULTISEND_BATCH {
            return Err(AirdropError::BatchTooLarge);
        }

        let mut total_tokens = 0i128;
        for i in 0..count {
            let item = items.get(i).unwrap();
            if item.amount <= 0 {
                return Err(AirdropError::InvalidAmount);
            }
            total_tokens += item.amount;
        }

        // Charge `max(20 XLM, 0.05 XLM * count)` minus holder discount -> FeeRouter
        let base_fee = ((count as i128) * FEE_PER_RECIPIENT_STROOPS).max(MIN_AIRDROP_FEE_STROOPS);
        Self::collect_fee(&env, &cfg, &sender, base_fee);

        let tok = token::Client::new(&env, &token_addr);
        for i in 0..count {
            let item = items.get(i).unwrap();
            tok.transfer(&sender, &item.recipient, &item.amount);
        }

        env.events().publish(
            (symbol_short!("airdrop"), symbol_short!("multi")),
            (sender, token_addr, count, total_tokens),
        );
        Ok(total_tokens)
    }

    /// Creates a Merkle-root Airdrop Inbox campaign.
    /// - Fee: `0.05 XLM * recipient_cap`, min `20 XLM`, max `100 XLM` (paying `100 XLM` unlocks unlimited claims).
    /// - Optional clawback requires `clawback_after == 0 || clawback_after >= now + 90 days`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_merkle_campaign(
        env: Env,
        creator: Address,
        token_addr: Address,
        merkle_root: BytesN<32>,
        total_tokens: i128,
        recipient_cap: u32,
        clawback_after: u64,
    ) -> Result<u64, AirdropError> {
        creator.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        if total_tokens <= 0 || recipient_cap == 0 {
            return Err(AirdropError::InvalidAmount);
        }

        let now = env.ledger().timestamp();
        if clawback_after != 0 && clawback_after < now.saturating_add(MIN_CLAWBACK_DELAY_SECS) {
            return Err(AirdropError::InvalidClawbackDelay);
        }

        let unlimited = recipient_cap >= UNLIMITED_CAP_THRESHOLD;
        let raw_fee = ((recipient_cap as i128) * FEE_PER_RECIPIENT_STROOPS)
            .clamp(MIN_AIRDROP_FEE_STROOPS, MAX_MERKLE_FEE_STROOPS);
        Self::collect_fee(&env, &cfg, &creator, raw_fee);

        // Pull campaign token escrow into AirdropHub
        token::Client::new(&env, &token_addr).transfer(
            &creator,
            &env.current_contract_address(),
            &total_tokens,
        );

        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextCampaignId)
            .unwrap_or(1);
        let campaign = MerkleCampaign {
            id,
            creator: creator.clone(),
            token: token_addr.clone(),
            merkle_root,
            total_tokens,
            tokens_claimed: 0,
            paid_recipient_cap: recipient_cap,
            unlimited_claims: unlimited,
            claims_processed: 0,
            created_at: now,
            clawback_after,
            clawed_back: false,
        };

        let ckey = DataKey::Campaign(id);
        env.storage().persistent().set(&ckey, &campaign);
        bump_persistent(&env, &ckey);
        env.storage()
            .instance()
            .set(&DataKey::NextCampaignId, &(id + 1));

        env.events().publish(
            (symbol_short!("airdrop"), symbol_short!("new")),
            (id, creator, token_addr, total_tokens, recipient_cap, unlimited),
        );
        Ok(id)
    }

    /// Claims from a Merkle Inbox campaign, strictly enforcing `claims_processed < paid_recipient_cap`
    /// unless `unlimited_claims == true` (`100 XLM` max fee paid).
    pub fn claim_merkle(
        env: Env,
        campaign_id: u64,
        index: u32,
        claimant: Address,
        amount: i128,
        proof: Vec<BytesN<32>>,
    ) -> Result<(), AirdropError> {
        claimant.require_auth();
        bump_instance(&env);

        if amount <= 0 {
            return Err(AirdropError::InvalidAmount);
        }
        let ckey = DataKey::Campaign(campaign_id);
        let mut c: MerkleCampaign = env
            .storage()
            .persistent()
            .get(&ckey)
            .ok_or(AirdropError::CampaignNotFound)?;

        if c.clawed_back {
            return Err(AirdropError::InsufficientCampaignBalance);
        }
        let claim_key = DataKey::Claimed(campaign_id, index);
        if env.storage().persistent().has(&claim_key) {
            return Err(AirdropError::AlreadyClaimed);
        }
        if !c.unlimited_claims && c.claims_processed >= c.paid_recipient_cap {
            return Err(AirdropError::RecipientCapReached);
        }
        if c.tokens_claimed + amount > c.total_tokens {
            return Err(AirdropError::InsufficientCampaignBalance);
        }

        let leaf = compute_leaf_hash(&env, campaign_id, index, &claimant, amount);
        if !verify_merkle_proof(&env, leaf, &proof, &c.merkle_root) {
            return Err(AirdropError::InvalidMerkleProof);
        }

        env.storage().persistent().set(&claim_key, &true);
        bump_persistent(&env, &claim_key);

        c.claims_processed += 1;
        c.tokens_claimed += amount;
        env.storage().persistent().set(&ckey, &c);
        bump_persistent(&env, &ckey);

        token::Client::new(&env, &c.token).transfer(
            &env.current_contract_address(),
            &claimant,
            &amount,
        );

        env.events().publish(
            (symbol_short!("airdrop"), symbol_short!("claim")),
            (campaign_id, index, claimant, amount),
        );
        Ok(())
    }

    /// Reclaims unclaimed tokens strictly after `clawback_after >= created_at + 90 days`.
    pub fn clawback_unclaimed(env: Env, campaign_id: u64) -> Result<i128, AirdropError> {
        bump_instance(&env);
        let ckey = DataKey::Campaign(campaign_id);
        let mut c: MerkleCampaign = env
            .storage()
            .persistent()
            .get(&ckey)
            .ok_or(AirdropError::CampaignNotFound)?;

        c.creator.require_auth();
        if c.clawback_after == 0 {
            return Err(AirdropError::ClawbackNotAllowed);
        }
        if env.ledger().timestamp() < c.clawback_after {
            return Err(AirdropError::ClawbackNotReached);
        }
        if c.clawed_back {
            return Err(AirdropError::InsufficientCampaignBalance);
        }

        let remaining = c.total_tokens.saturating_sub(c.tokens_claimed);
        c.clawed_back = true;
        env.storage().persistent().set(&ckey, &c);
        bump_persistent(&env, &ckey);

        if remaining > 0 {
            token::Client::new(&env, &c.token).transfer(
                &env.current_contract_address(),
                &c.creator,
                &remaining,
            );
        }
        Ok(remaining)
    }

    pub fn get_campaign(env: Env, campaign_id: u64) -> Option<MerkleCampaign> {
        let ckey = DataKey::Campaign(campaign_id);
        let res = env.storage().persistent().get(&ckey);
        if res.is_some() {
            bump_persistent(&env, &ckey);
        }
        res
    }

    pub fn is_claimed(env: Env, campaign_id: u64, index: u32) -> bool {
        env.storage()
            .persistent()
            .has(&DataKey::Claimed(campaign_id, index))
    }

    fn load_config(env: &Env) -> Result<AirdropConfig, AirdropError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(AirdropError::NotInitialized)
    }

    fn collect_fee(env: &Env, cfg: &AirdropConfig, payer: &Address, base_fee: i128) {
        let disc: u32 = env.invoke_contract(
            &cfg.fee_router,
            &Symbol::new(env, "get_discount_pct"),
            vec![env, payer.clone().into_val(env)],
        );
        let net_fee = mul_div_floor(base_fee, (100 - disc.min(35)) as i128, 100);
        if net_fee > 0 {
            token::Client::new(env, &cfg.xlm_token).transfer(payer, &cfg.fee_router, &net_fee);
            env.invoke_contract::<Val>(
                &cfg.fee_router,
                &Symbol::new(env, "route_xlm"),
                vec![env, net_fee.into_val(env), true.into_val(env)],
            );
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
    use saturn_math::STROOP;
    use soroban_sdk::{
        testutils::{Address as _, EnvTestConfig, Ledger},
        token::StellarAssetClient,
    };

    #[test]
    fn test_merkle_recipient_cap_and_90d_clawback() {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.mock_all_auths();
        env.ledger().with_mut(|l| l.timestamp = 1_770_000_000);

        let admin = Address::generate(&env);
        let foundation = Address::generate(&env);
        let xlm_id = env.register_stellar_asset_contract_v2(admin.clone()).address();
        let drop_tok_id = env.register_stellar_asset_contract_v2(admin.clone()).address();
        let gov_id = env.register(Governance, ());
        let bh_id = env.register(BlackHole, ());
        let amm_id = env.register(SaturnAMM, ());
        let router_id = env.register(FeeRouter, ());
        let hub_id = env.register(AirdropHub, ());

        FeeRouterClient::new(&env, &router_id).initialize(&gov_id, &foundation, &xlm_id, &amm_id, &bh_id);
        let hub = AirdropHubClient::new(&env, &hub_id);
        hub.initialize(&gov_id, &xlm_id, &router_id);

        let creator = Address::generate(&env);
        let alice = Address::generate(&env);
        let bob = Address::generate(&env);
        StellarAssetClient::new(&env, &xlm_id).mint(&creator, &(1_000 * STROOP));
        StellarAssetClient::new(&env, &drop_tok_id).mint(&creator, &(10_000 * STROOP));

        // Build 2-leaf Merkle tree for campaign_id = 1
        let leaf0 = compute_leaf_hash(&env, 1, 0, &alice, 1_000 * STROOP);
        let leaf1 = compute_leaf_hash(&env, 1, 1, &bob, 1_000 * STROOP);
        let a0 = leaf0.to_array();
        let a1 = leaf1.to_array();
        let mut combined = [0u8; 64];
        if a0 <= a1 {
            combined[..32].copy_from_slice(&a0);
            combined[32..].copy_from_slice(&a1);
        } else {
            combined[..32].copy_from_slice(&a1);
            combined[32..].copy_from_slice(&a0);
        }
        let root: BytesN<32> = env.crypto().sha256(&Bytes::from_slice(&env, &combined)).into();

        // Rejects clawback < 90 days
        let too_soon = env.ledger().timestamp() + 30 * DAY_SECS;
        assert_eq!(
            hub.try_create_merkle_campaign(
                &creator,
                &drop_tok_id,
                &root,
                &(2_000 * STROOP),
                &1u32,
                &too_soon,
            ),
            Err(Ok(AirdropError::InvalidClawbackDelay))
        );

        // Create campaign paying for recipient_cap = 1 (so 2nd claimant MUST be blocked!)
        let clawback_at = env.ledger().timestamp() + MIN_CLAWBACK_DELAY_SECS;
        let cid = hub.create_merkle_campaign(
            &creator,
            &drop_tok_id,
            &root,
            &(2_000 * STROOP),
            &1u32,
            &clawback_at,
        );
        assert_eq!(cid, 1);

        // Alice claims index 0 cleanly
        hub.claim_merkle(&cid, &0, &alice, &(1_000 * STROOP), &vec![&env, leaf1.clone()]);
        assert_eq!(token::Client::new(&env, &drop_tok_id).balance(&alice), 1_000 * STROOP);

        // Bob has a valid proof for index 1, but paid_recipient_cap == 1 => MUST reject!
        assert_eq!(
            hub.try_claim_merkle(&cid, &1, &bob, &(1_000 * STROOP), &vec![&env, leaf0]),
            Err(Ok(AirdropError::RecipientCapReached))
        );

        // Clawback rejected before 90d, succeeds at >= 90d
        assert_eq!(
            hub.try_clawback_unclaimed(&cid),
            Err(Ok(AirdropError::ClawbackNotReached))
        );
        env.ledger().with_mut(|l| l.timestamp = clawback_at);
        let reclaimed = hub.clawback_unclaimed(&cid);
        assert_eq!(reclaimed, 1_000 * STROOP);
    }
}
