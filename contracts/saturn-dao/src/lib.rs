#![no_std]

//! SaturnDAO — On-Chain `STRN` Stake-Power (`SP`) Proposal & Voting Registry.
//!
//! Audit-Hardened Invariants (SATURN_MASTER_PLAN.md v2.1):
//! - Proposal creation requires `>= 10,000 SP` from lots aged `>= 72h` + `250 STRN` refundable deposit.
//! - Snapshots `proposal.snapshot_total_sp` at `proposal.created_at`.
//! - Voting strictly requires `lot.staked_at < proposal.created_at` AND `>= 72h` lot age
//!   (blocking flash-staking and Wallet A -> Wallet B hop voting).
//! - Locks voter's `StakingPool.power_down()` until `proposal.ends_at`.
//! - Stores votes in individual `Persistent` `DataKey::Vote(proposal_id, voter)` entries
//!   (zero unbounded inline `Vec`/`Map`).
//! - Explicit deposit refund rule:
//!   refunded iff `for_sp >= min(5% of snapshot_total_sp, 50_000 SP) || for_sp > against_sp`;
//!   otherwise transferred via plain SEP-41 push to `STRN` `StakingPool`.

use saturn_math::{
    mul_div_floor, DAY_SECS, INSTANCE_BUMP_AMOUNT, INSTANCE_LIFETIME_THRESHOLD,
    PERSISTENT_BUMP_AMOUNT, PERSISTENT_LIFETIME_THRESHOLD, STROOP,
};
use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, symbol_short, token, vec, Address, BytesN,
    Env, IntoVal, String, Symbol, Val, Vec,
};

pub const MIN_PROPOSAL_WARMED_SP: i128 = 10_000 * STROOP; // 10,000 SP
pub const PROPOSAL_DEPOSIT_STRN: i128 = 250 * STROOP; // 250 STRN
pub const REFUND_SP_CAP: i128 = 50_000 * STROOP; // 50,000 SP
pub const MIN_VOTING_DURATION_SECS: u64 = 3 * DAY_SECS; // 3 days
pub const MAX_VOTING_DURATION_SECS: u64 = 14 * DAY_SECS; // 14 days

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum DaoError {
    AlreadyInitialized = 1,
    NotInitialized = 2,
    InsufficientWarmedSp = 3,
    InvalidDuration = 4,
    ProposalNotFound = 5,
    VotingClosed = 6,
    VotingStillOpen = 7,
    AlreadyVoted = 8,
    NoEligibleVoteSp = 9,
    AlreadyFinalized = 10,
    Unauthorized = 11,
}

#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FoundationStatus {
    PendingReview = 0,
    Implemented = 1,
    Declined = 2,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DaoConfig {
    pub governance: Address,
    pub strn_token: Address,
    pub strn_staking_pool: Address,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Proposal {
    pub id: u64,
    pub proposer: Address,
    pub title: String,
    pub description_uri: String,
    pub created_at: u64,
    pub ends_at: u64,
    pub snapshot_total_sp: i128,
    pub for_sp: i128,
    pub against_sp: i128,
    pub finalized: bool,
    pub passed: bool,
    pub deposit_refunded: bool,
    pub foundation_status: FoundationStatus,
    pub resolution_ref: String,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VoteReceipt {
    pub support: bool,
    pub weight_sp: i128,
    pub voted_at: u64,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Config,
    NextProposalId,
    Proposal(u64),
    Vote(u64, Address), // Individual Persistent entry per (proposal_id, voter)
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
pub struct SaturnDAO;

#[contractimpl]
impl SaturnDAO {
    pub fn initialize(
        env: Env,
        governance: Address,
        strn_token: Address,
        strn_staking_pool: Address,
    ) -> Result<(), DaoError> {
        if env.storage().instance().has(&DataKey::Config) {
            return Err(DaoError::AlreadyInitialized);
        }
        let cfg = DaoConfig {
            governance,
            strn_token,
            strn_staking_pool,
        };
        env.storage().instance().set(&DataKey::Config, &cfg);
        env.storage().instance().set(&DataKey::NextProposalId, &1u64);
        bump_instance(&env);
        Ok(())
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) -> Result<(), DaoError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();
        env.deployer().update_current_contract_wasm(new_wasm_hash);
        Ok(())
    }

    /// Creates a proposal (requires `>= 10,000 SP` utility-warmed `>= 72h` + `250 STRN` deposit).
    pub fn create_proposal(
        env: Env,
        proposer: Address,
        title: String,
        description_uri: String,
        duration_secs: u64,
    ) -> Result<u64, DaoError> {
        proposer.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        if !(MIN_VOTING_DURATION_SECS..=MAX_VOTING_DURATION_SECS).contains(&duration_secs) {
            return Err(DaoError::InvalidDuration);
        }

        // Verify >= 10,000 utility-warmed SP (>= 72h lot age)
        let warmed_sp: i128 = env.invoke_contract(
            &cfg.strn_staking_pool,
            &Symbol::new(&env, "warmed_sp"),
            vec![&env, proposer.clone().into_val(&env)],
        );
        if warmed_sp < MIN_PROPOSAL_WARMED_SP {
            return Err(DaoError::InsufficientWarmedSp);
        }

        // Pull 250 STRN refundable deposit
        token::Client::new(&env, &cfg.strn_token).transfer(
            &proposer,
            &env.current_contract_address(),
            &PROPOSAL_DEPOSIT_STRN,
        );

        // Snapshot global total SP at proposal creation
        let snapshot_total_sp: i128 = env.invoke_contract(
            &cfg.strn_staking_pool,
            &Symbol::new(&env, "total_sp"),
            vec![&env],
        );

        let now = env.ledger().timestamp();
        let id: u64 = env
            .storage()
            .instance()
            .get(&DataKey::NextProposalId)
            .unwrap_or(1);

        let prop = Proposal {
            id,
            proposer: proposer.clone(),
            title: title.clone(),
            description_uri,
            created_at: now,
            ends_at: now.saturating_add(duration_secs),
            snapshot_total_sp,
            for_sp: 0,
            against_sp: 0,
            finalized: false,
            passed: false,
            deposit_refunded: false,
            foundation_status: FoundationStatus::PendingReview,
            resolution_ref: String::from_str(&env, ""),
        };

        let pkey = DataKey::Proposal(id);
        env.storage().persistent().set(&pkey, &prop);
        bump_persistent(&env, &pkey);
        env.storage()
            .instance()
            .set(&DataKey::NextProposalId, &(id + 1));

        env.events().publish(
            (symbol_short!("dao"), symbol_short!("prop")),
            (id, proposer, snapshot_total_sp, prop.ends_at),
        );
        Ok(id)
    }

    /// Casts a vote weighted by eligible `STRN` `SP` (`lot.staked_at < proposal.created_at` AND `>= 72h` old)
    /// and locks voter's `power_down()` until `proposal.ends_at`.
    pub fn vote(
        env: Env,
        voter: Address,
        proposal_id: u64,
        support: bool,
    ) -> Result<i128, DaoError> {
        voter.require_auth();
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        let pkey = DataKey::Proposal(proposal_id);
        let mut prop: Proposal = env
            .storage()
            .persistent()
            .get(&pkey)
            .ok_or(DaoError::ProposalNotFound)?;

        let now = env.ledger().timestamp();
        if now >= prop.ends_at {
            return Err(DaoError::VotingClosed);
        }

        let vkey = DataKey::Vote(proposal_id, voter.clone());
        if env.storage().persistent().has(&vkey) {
            return Err(DaoError::AlreadyVoted);
        }

        // Query anti-hop & anti-flash-stake eligible SP (`staked_at < created_at && age >= 72h`)
        let weight_sp: i128 = env.invoke_contract(
            &cfg.strn_staking_pool,
            &Symbol::new(&env, "eligible_dao_sp"),
            vec![&env, voter.clone().into_val(&env), prop.created_at.into_val(&env)],
        );
        if weight_sp <= 0 {
            return Err(DaoError::NoEligibleVoteSp);
        }

        // Lock voter's power_down() on StakingPool until proposal.ends_at
        let lock_args: Vec<Val> = vec![
            &env,
            voter.clone().into_val(&env),
            prop.ends_at.into_val(&env),
        ];
        env.invoke_contract::<Val>(
            &cfg.strn_staking_pool,
            &Symbol::new(&env, "lock_for_dao_vote"),
            lock_args,
        );

        let receipt = VoteReceipt {
            support,
            weight_sp,
            voted_at: now,
        };
        env.storage().persistent().set(&vkey, &receipt);
        bump_persistent(&env, &vkey);

        if support {
            prop.for_sp += weight_sp;
        } else {
            prop.against_sp += weight_sp;
        }
        env.storage().persistent().set(&pkey, &prop);
        bump_persistent(&env, &pkey);

        env.events().publish(
            (symbol_short!("dao"), symbol_short!("vote")),
            (proposal_id, voter, support, weight_sp),
        );
        Ok(weight_sp)
    }

    /// Permissionless finalization after `ends_at`: enforces the explicit deposit refund rule
    /// (`for_sp >= min(5% of snapshot_total_sp, 50,000 SP) || for_sp > against_sp`).
    pub fn finalize_proposal(env: Env, proposal_id: u64) -> Result<(bool, bool), DaoError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;

        let pkey = DataKey::Proposal(proposal_id);
        let mut prop: Proposal = env
            .storage()
            .persistent()
            .get(&pkey)
            .ok_or(DaoError::ProposalNotFound)?;

        if prop.finalized {
            return Err(DaoError::AlreadyFinalized);
        }
        if env.ledger().timestamp() < prop.ends_at {
            return Err(DaoError::VotingStillOpen);
        }

        let quorum_5pct = mul_div_floor(prop.snapshot_total_sp, 5, 100);
        let refund_threshold = quorum_5pct.min(REFUND_SP_CAP);

        let passed = prop.for_sp > prop.against_sp && prop.for_sp > 0;
        let refund = prop.for_sp >= refund_threshold || prop.for_sp > prop.against_sp;

        prop.finalized = true;
        prop.passed = passed;
        prop.deposit_refunded = refund;
        env.storage().persistent().set(&pkey, &prop);
        bump_persistent(&env, &pkey);

        let strn = token::Client::new(&env, &cfg.strn_token);
        let self_addr = env.current_contract_address();
        if refund {
            strn.transfer(&self_addr, &prop.proposer, &PROPOSAL_DEPOSIT_STRN);
        } else {
            // Slashed spam deposit flows via plain SEP-41 push to STRN StakingPool
            strn.transfer(&self_addr, &cfg.strn_staking_pool, &PROPOSAL_DEPOSIT_STRN);
        }

        env.events().publish(
            (symbol_short!("dao"), symbol_short!("final")),
            (proposal_id, passed, refund),
        );
        Ok((passed, refund))
    }

    /// Foundation review status update (`Implemented` / `Declined` + tx reference).
    pub fn set_foundation_status(
        env: Env,
        proposal_id: u64,
        status: FoundationStatus,
        resolution_ref: String,
    ) -> Result<(), DaoError> {
        bump_instance(&env);
        let cfg = Self::load_config(&env)?;
        cfg.governance.require_auth();

        let pkey = DataKey::Proposal(proposal_id);
        let mut prop: Proposal = env
            .storage()
            .persistent()
            .get(&pkey)
            .ok_or(DaoError::ProposalNotFound)?;

        prop.foundation_status = status;
        prop.resolution_ref = resolution_ref;
        env.storage().persistent().set(&pkey, &prop);
        bump_persistent(&env, &pkey);
        Ok(())
    }

    pub fn get_proposal(env: Env, proposal_id: u64) -> Option<Proposal> {
        let pkey = DataKey::Proposal(proposal_id);
        let res = env.storage().persistent().get(&pkey);
        if res.is_some() {
            bump_persistent(&env, &pkey);
        }
        res
    }

    pub fn get_vote(env: Env, proposal_id: u64, voter: Address) -> Option<VoteReceipt> {
        let vkey = DataKey::Vote(proposal_id, voter);
        let res = env.storage().persistent().get(&vkey);
        if res.is_some() {
            bump_persistent(&env, &vkey);
        }
        res
    }

    pub fn proposal_count(env: Env) -> u64 {
        bump_instance(&env);
        env.storage()
            .instance()
            .get::<DataKey, u64>(&DataKey::NextProposalId)
            .unwrap_or(1)
            .saturating_sub(1)
    }

    fn load_config(env: &Env) -> Result<DaoConfig, DaoError> {
        env.storage()
            .instance()
            .get(&DataKey::Config)
            .ok_or(DaoError::NotInitialized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saturn_amm::{SaturnAMM, SaturnAMMClient};
    use saturn_black_hole::BlackHole;
    use saturn_fee_router::{FeeRouter, FeeRouterClient};
    use saturn_governance::Governance;
    use saturn_launchpad_factory::{LaunchpadFactory, LaunchpadFactoryClient};
    use saturn_math::{STRN_MIN_EFFECTIVE_SP, STRN_TOTAL_SUPPLY, WARMUP_SECS};
    use saturn_staking_pool::{StakingError, StakingPool, StakingPoolClient};
    use saturn_token::{SaturnToken, SaturnTokenClient};
    use saturn_token_locker::{TokenLocker, TokenLockerClient};
    use soroban_sdk::{
        testutils::{Address as _, EnvTestConfig, Ledger},
        token::StellarAssetClient,
    };

    #[test]
    fn test_dao_flash_stake_hop_vote_lock_and_deposit_refund() {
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
        let locker_id = env.register(TokenLocker, ());
        let router_id = env.register(FeeRouter, ());
        let amm_id = env.register(SaturnAMM, ());
        let factory_id = env.register(LaunchpadFactory, ());

        TokenLockerClient::new(&env, &locker_id).initialize(&xlm_id, &router_id, &factory_id);
        FeeRouterClient::new(&env, &router_id).initialize(&gov_id, &foundation, &xlm_id, &amm_id, &bh_id);
        SaturnAMMClient::new(&env, &amm_id).initialize(&gov_id, &xlm_id, &router_id, &bh_id, &factory_id);
        let dummy = BytesN::from_array(&env, &[0u8; 32]);
        LaunchpadFactoryClient::new(&env, &factory_id).initialize(
            &gov_id, &foundation, &xlm_id, &router_id, &bh_id, &locker_id, &amm_id, &dummy, &dummy,
        );

        let strn_id = env.register(
            SaturnToken,
            (
                String::from_str(&env, "Saturn"),
                String::from_str(&env, "STRN"),
                STRN_TOTAL_SUPPLY,
                factory_id.clone(),
                foundation.clone(),
                factory_id.clone(),
                String::from_str(&env, "ar://strn"),
                bh_id.clone(),
            ),
        );
        let sp_id = env.register(
            StakingPool,
            (
                gov_id.clone(),
                strn_id.clone(),
                xlm_id.clone(),
                amm_id.clone(),
                factory_id.clone(),
                STRN_MIN_EFFECTIVE_SP,
            ),
        );

        let factory = LaunchpadFactoryClient::new(&env, &factory_id);
        factory.create_launch_predeployed(&foundation, &strn_id, &sp_id, &true);

        let whale = Address::generate(&env);
        StellarAssetClient::new(&env, &xlm_id).mint(&whale, &(60_000 * STROOP));
        factory.buy(&whale, &strn_id, &(55_000 * STROOP), &1);

        let dao_id = env.register(SaturnDAO, ());
        let dao = SaturnDAOClient::new(&env, &dao_id);
        dao.initialize(&gov_id, &strn_id, &sp_id);

        let sp = StakingPoolClient::new(&env, &sp_id);
        sp.set_saturn_dao(&dao_id);
        let strn = SaturnTokenClient::new(&env, &strn_id);

        // Setup Proposer (staked >= 72h ago) and Flash/Hop Attacker
        let proposer = Address::generate(&env);
        let attacker = Address::generate(&env);
        strn.transfer(&whale, &proposer, &(25_000 * STROOP));
        strn.transfer(&whale, &attacker, &(25_000 * STROOP));

        sp.stake(&proposer, &(20_000 * STROOP));

        // Flash-stake proposer blocked BEFORE 72h warmup!
        assert_eq!(
            dao.try_create_proposal(
                &proposer,
                &String::from_str(&env, "SIP-1"),
                &String::from_str(&env, "ar://sip1"),
                &MIN_VOTING_DURATION_SECS,
            ),
            Err(Ok(DaoError::InsufficientWarmedSp))
        );

        // Advance >= 72h -> proposer now warmed!
        env.ledger().with_mut(|l| l.timestamp += WARMUP_SECS + 10);
        let prop_id = dao.create_proposal(
            &proposer,
            &String::from_str(&env, "SIP-1"),
            &String::from_str(&env, "ar://sip1"),
            &MIN_VOTING_DURATION_SECS,
        );

        // Attacker stakes AFTER proposal.created_at and even waits 72h (Wait: voting is 3 days, so stakes 1s after creation)
        env.ledger().with_mut(|l| l.timestamp += 1);
        sp.stake(&attacker, &(20_000 * STROOP));
        assert_eq!(
            dao.try_vote(&attacker, &prop_id, &false),
            Err(Ok(DaoError::NoEligibleVoteSp)),
            "Post-proposal stake / hop-vote MUST be rejected!"
        );

        // Proposer votes FOR -> power_down() locked until proposal.ends_at!
        let weight = dao.vote(&proposer, &prop_id, &true);
        assert!(weight >= 20_000 * STROOP);
        assert_eq!(
            sp.try_power_down(&proposer, &(1_000 * STROOP)),
            Err(Ok(StakingError::DaoVoteLocked)),
            "Voter power_down() must remain locked until proposal.ends_at!"
        );

        // Advance past voting end -> finalize refunds 250 STRN deposit and unlocks power_down()!
        env.ledger().with_mut(|l| l.timestamp += MIN_VOTING_DURATION_SECS + 10);
        let bal_before = strn.balance(&proposer);
        let (passed, refunded) = dao.finalize_proposal(&prop_id);
        assert!(passed && refunded);
        assert_eq!(strn.balance(&proposer) - bal_before, PROPOSAL_DEPOSIT_STRN);

        // Power down now unlocked
        sp.power_down(&proposer, &(1_000 * STROOP));
    }
}
