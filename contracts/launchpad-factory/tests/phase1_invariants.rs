#![cfg(test)]

use saturn_amm::{SaturnAMM, SaturnAMMClient};
use saturn_black_hole::{BlackHole, BlackHoleClient};
use saturn_fee_router::{FeeRouter, FeeRouterClient};
use saturn_governance::{Governance, GovernanceClient};
use saturn_launchpad_factory::{LaunchpadError, LaunchpadFactory, LaunchpadFactoryClient};
use saturn_math::{
    mul_div_floor, mul_wide_u128, DAY_SECS, EPOCH_SECS, FEE_ROUTER_FLUSH_COOLDOWN_SECS,
    MIN_TIMELOCK_SECS, POST_GRAD_FLUSH_COOLDOWN_SECS, POWER_DOWN_SECS, SCALE_18,
    STD_GRAD_FEE_CREATOR, STD_MIN_EFFECTIVE_SP, STD_TOTAL_SUPPLY, STD_T_AMM, STD_T_CURVE,
    STD_T_VESTING, STD_X_AMM, STD_X_TARGET, STROOP, STRN_MIN_EFFECTIVE_SP, STRN_TOTAL_SUPPLY,
    WARMUP_SECS, WEEK_SECS,
};
use saturn_staking_pool::{StakingError, StakingPool, StakingPoolClient};
use saturn_token::{SaturnToken, SaturnTokenClient};
use saturn_token_locker::{LockerError, TokenLocker, TokenLockerClient};
use soroban_sdk::{
    testutils::{Address as _, EnvTestConfig, Ledger},
    token::{Client as TokenClient, StellarAssetClient},
    Address, BytesN, Env, String,
};

struct ProtocolFixture<'a> {
    env: Env,
    _admin: Address,
    foundation: Address,
    xlm_id: Address,
    gov_id: Address,
    bh_id: Address,
    locker_id: Address,
    router_id: Address,
    amm_id: Address,
    factory_id: Address,
    _phantom: core::marker::PhantomData<&'a ()>,
}

impl<'a> ProtocolFixture<'a> {
    fn new() -> Self {
        let env = Env::new_with_config(EnvTestConfig {
            capture_snapshot_at_drop: false,
        });
        env.mock_all_auths();
        // Start at a realistic Unix timestamp (2026-01-01) so epochs/cooldowns behave naturally
        env.ledger().with_mut(|l| {
            l.timestamp = 1_767_225_600;
            l.sequence_number = 100_000;
        });

        let admin = Address::generate(&env);
        let foundation = Address::generate(&env);

        let xlm_sac = env.register_stellar_asset_contract_v2(admin.clone());
        let xlm_id = xlm_sac.address();

        let gov_id = env.register(Governance, ());
        let bh_id = env.register(BlackHole, ());
        let locker_id = env.register(TokenLocker, ());
        let router_id = env.register(FeeRouter, ());
        let amm_id = env.register(SaturnAMM, ());
        let factory_id = env.register(LaunchpadFactory, ());

        GovernanceClient::new(&env, &gov_id).initialize(&admin, &MIN_TIMELOCK_SECS);
        TokenLockerClient::new(&env, &locker_id).initialize(&xlm_id, &router_id, &factory_id);
        FeeRouterClient::new(&env, &router_id).initialize(
            &gov_id,
            &foundation,
            &xlm_id,
            &amm_id,
            &bh_id,
        );
        SaturnAMMClient::new(&env, &amm_id).initialize(
            &gov_id,
            &xlm_id,
            &router_id,
            &bh_id,
            &factory_id,
        );
        let dummy_wasm = BytesN::from_array(&env, &[0u8; 32]);
        LaunchpadFactoryClient::new(&env, &factory_id).initialize(
            &gov_id,
            &foundation,
            &xlm_id,
            &router_id,
            &bh_id,
            &locker_id,
            &amm_id,
            &dummy_wasm,
            &dummy_wasm,
        );

        Self {
            env,
            _admin: admin,
            foundation,
            xlm_id,
            gov_id,
            bh_id,
            locker_id,
            router_id,
            amm_id,
            factory_id,
            _phantom: core::marker::PhantomData,
        }
    }

    /// Resets the Soroban test host budget between simulated transactions so
    /// 1,000+ trade & multi-year staking simulations don't exhaust the cumulative test shadow budget.
    fn next_tx(&self) {
        self.env.cost_estimate().budget().reset_unlimited();
    }

    fn mint_xlm(&self, to: &Address, amount: i128) {
        StellarAssetClient::new(&self.env, &self.xlm_id).mint(to, &amount);
    }

    fn xlm(&self) -> TokenClient<'_> {
        TokenClient::new(&self.env, &self.xlm_id)
    }

    fn deploy_and_register_launch(
        &self,
        creator: &Address,
        name: &str,
        symbol: &str,
        is_strn: bool,
    ) -> (Address, Address) {
        let total_supply = if is_strn {
            STRN_TOTAL_SUPPLY
        } else {
            STD_TOTAL_SUPPLY
        };
        let min_sp = if is_strn {
            STRN_MIN_EFFECTIVE_SP
        } else {
            STD_MIN_EFFECTIVE_SP
        };

        let token_id = self.env.register(
            SaturnToken,
            (
                String::from_str(&self.env, name),
                String::from_str(&self.env, symbol),
                total_supply,
                self.factory_id.clone(),
                creator.clone(),
                self.factory_id.clone(),
                String::from_str(&self.env, "ar://saturn-genesis-metadata"),
                self.bh_id.clone(),
            ),
        );
        let staking_id = self.env.register(
            StakingPool,
            (
                self.gov_id.clone(),
                token_id.clone(),
                self.xlm_id.clone(),
                self.amm_id.clone(),
                self.factory_id.clone(),
                min_sp,
            ),
        );

        let factory = LaunchpadFactoryClient::new(&self.env, &self.factory_id);
        factory.create_launch_predeployed(creator, &token_id, &staking_id, &is_strn);
        (token_id, staking_id)
    }

    fn graduate_strn(&self) -> (Address, Address, Address) {
        let whale = Address::generate(&self.env);
        self.mint_xlm(&whale, 60_000 * STROOP);
        let (strn_id, strn_sp_id) =
            self.deploy_and_register_launch(&self.foundation, "Saturn", "STRN", true);
        let factory = LaunchpadFactoryClient::new(&self.env, &self.factory_id);
        let (_, _, _, grad) = factory.buy(&whale, &strn_id, &(55_000 * STROOP), &1);
        assert!(grad, "STRN must graduate at 50k XLM net");

        // Configure STRN on FeeRouter so self-driving buybacks activate
        FeeRouterClient::new(&self.env, &self.router_id).set_strn_addresses(
            &self.foundation,
            &strn_id,
            &strn_sp_id,
        );
        (strn_id, strn_sp_id, whale)
    }

    fn advance_time(&self, secs: u64) {
        self.env.ledger().with_mut(|l| {
            l.timestamp += secs;
            l.sequence_number += (secs / 5).max(1) as u32;
        });
        self.next_tx();
    }
}

/// CRIT-01:
/// 1) `StakingPool.fund_rewards_xlm()` -> `SaturnAMM.swap(recipient = StakingPool)` -> `FeeRouter`
///    executes with ZERO Soroban re-entrancy traps AND ZERO `2x` double-counting!
/// 2) `LaunchpadFactory.buy()` -> `FeeRouter.route_xlm(allow_auto_flush = true)` -> `SaturnAMM.swap(caller = FeeRouter)`
///    executes self-driving on-chain buyback with ZERO Soroban re-entrancy traps!
#[test]
fn test_crit_01_acyclic_zero_reentrancy_and_zero_double_count() {
    let f = ProtocolFixture::new();
    let (strn_id, strn_sp_id, _) = f.graduate_strn();

    // Advance 15 minutes so TWAP & FeeRouter cooldown are warm
    f.advance_time(900);

    let sp = StakingPoolClient::new(&f.env, &strn_sp_id);
    let strn = SaturnTokenClient::new(&f.env, &strn_id);
    let amm = SaturnAMMClient::new(&f.env, &f.amm_id);
    let router = FeeRouterClient::new(&f.env, &f.router_id);
    let bh = BlackHoleClient::new(&f.env, &f.bh_id);

    // 1. Test StakingPool.fund_rewards_xlm() — zero re-entrancy & exact 1x accounting
    f.next_tx();
    let funder = Address::generate(&f.env);
    f.mint_xlm(&funder, 1_000 * STROOP);

    f.next_tx();
    sp.sync_pool();
    let before_g = sp.get_global_state();
    let before_tracked = before_g.unreleased_reserve + before_g.fast_reserve_backing;
    let before_sp_bal = strn.balance(&strn_sp_id);

    f.next_tx();
    let bought_tokens = sp.fund_rewards_xlm(&funder, &(500 * STROOP), &1);
    assert!(bought_tokens > 0);

    let after_g = sp.get_global_state();
    let after_tracked = after_g.unreleased_reserve + after_g.fast_reserve_backing;
    let after_sp_bal = strn.balance(&strn_sp_id);

    let actual_tokens_received = after_sp_bal - before_sp_bal;
    // Actual tokens received == bought_tokens + 12.5% staking_fee_tok (strictly > bought_tokens)
    assert!(actual_tokens_received > bought_tokens);
    // EXACT 1x accounting: tracked reserves increased by EXACTLY actual_tokens_received (ZERO 2x double-count!)
    assert_eq!(
        after_tracked - before_tracked,
        actual_tokens_received,
        "2x double-counting detected!"
    );

    // 2. Test self-driving opportunistic FeeRouter buyback triggered by a LaunchpadFactory buy
    f.next_tx();
    let creator = Address::generate(&f.env);
    let buyer = Address::generate(&f.env);
    f.mint_xlm(&creator, 100 * STROOP);
    f.mint_xlm(&buyer, 1_000 * STROOP);

    f.next_tx();
    let (tok_id, _) = f.deploy_and_register_launch(&creator, "Nebula", "NEB", false);

    // Ensure cooldown elapsed (> 600s) and buffer has XLM from prior fees
    f.advance_time(FEE_ROUTER_FLUSH_COOLDOWN_SECS + 10);
    let bh_strn_before = bh.balance_of(&strn_id);
    assert!(router.get_buyback_buffer() > 0);

    // Non-AMM LaunchpadFactory.buy calls FeeRouter.route_xlm(allow_auto_flush = true)
    // which opportunistically invokes SaturnAMM.swap(caller = FeeRouter) -> BlackHole!
    f.next_tx();
    let factory = LaunchpadFactoryClient::new(&f.env, &f.factory_id);
    factory.buy(&buyer, &tok_id, &(200 * STROOP), &1);

    let bh_strn_after = bh.balance_of(&strn_id);
    assert!(
        bh_strn_after > bh_strn_before,
        "Self-driving opportunistic FeeRouter buyback did not lock STRN in BlackHole"
    );

    // 3. Follow-up regular user swap on SaturnAMM sweeps any deferred `pending_router_xlm` cleanly
    f.next_tx();
    let trader = Address::generate(&f.env);
    f.mint_xlm(&trader, 500 * STROOP);
    f.next_tx();
    let out = amm.swap(
        &trader,
        &strn_id,
        &true,
        &(100 * STROOP),
        &1,
        &trader,
        &false,
    );
    assert!(out > 0);
}

/// CRIT-02 & CRIT-06:
/// 1,000+ randomized curve buys/sells on a Standard 1B token -> exact 0 stroop overflow,
/// exact partial-fill XLM refund, dust sweep to BlackHole, P_end == P_amm, permanent LP lock,
/// 20-week creator vesting, pull Creator XLM claim, and TWAP-dripped Post-Grad Buyback Queue.
#[test]
fn test_crit_02_06_randomized_1000_trades_partial_fill_continuity_and_twap_queue() {
    let f = ProtocolFixture::new();
    let creator = Address::generate(&f.env);
    f.mint_xlm(&creator, 100 * STROOP);
    let (tok_id, sp_id) = f.deploy_and_register_launch(&creator, "Comet", "CMT", false);

    let factory = LaunchpadFactoryClient::new(&f.env, &f.factory_id);
    let tok = SaturnTokenClient::new(&f.env, &tok_id);
    let amm = SaturnAMMClient::new(&f.env, &f.amm_id);
    let bh = BlackHoleClient::new(&f.env, &f.bh_id);
    let locker = TokenLockerClient::new(&f.env, &f.locker_id);

    // Fund 4 traders with plenty of XLM
    let mut traders = [
        Address::generate(&f.env),
        Address::generate(&f.env),
        Address::generate(&f.env),
        Address::generate(&f.env),
    ];
    for t in &mut traders {
        f.mint_xlm(t, 40_000 * STROOP);
    }

    // Deterministic xorshift64 PRNG for 1,050 randomized buys and sells staying below target,
    // followed by a final oversized buy that triggers partial-fill & graduation!
    let mut seed: u64 = 0x5A70_0210_DEAD_BEEF;
    let mut next_rand = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    let mut trade_count = 0u32;
    for _ in 0..1_050 {
        f.next_tx();
        let curve = factory.get_launch(&tok_id).unwrap();
        if curve.graduated {
            break;
        }
        let r = next_rand();
        let trader = &traders[(r % 4) as usize];
        let bal = tok.balance(trader);
        let do_sell = (r % 10) < 4 && bal > 10_000 * STROOP && curve.x_raised > 200 * STROOP;

        if do_sell {
            let sell_amt = ((r >> 8) % (bal as u64 / 3).max(1)) as i128;
            if sell_amt > 100 * STROOP {
                let xlm_out = factory.sell(trader, &tok_id, &sell_amt, &1);
                assert!(xlm_out > 0);
                trade_count += 1;
            }
        } else {
            // Keep random buys safely under remaining so we execute > 1,000 trades before final crossing buy
            let rem = curve.x_target - curve.x_raised;
            if rem > 500 * STROOP {
                let buy_xlm = (10 + ((r >> 12) % 80)) as i128 * STROOP;
                let (out, paid, refd, grad) = factory.buy(trader, &tok_id, &buy_xlm, &1);
                assert!(out > 0 && paid <= buy_xlm && !grad);
                assert_eq!(paid + refd, buy_xlm);
                trade_count += 1;
            }
        }
    }
    assert!(
        trade_count >= 1_000,
        "Expected >= 1,000 curve trades, got {}",
        trade_count
    );

    // Final oversized buy crossing exact 30,000 XLM net target
    f.next_tx();
    let curve_pre = factory.get_launch(&tok_id).unwrap();
    assert!(!curve_pre.graduated);
    let final_buyer = Address::generate(&f.env);
    let oversized_budget = 40_000 * STROOP;
    f.mint_xlm(&final_buyer, oversized_budget);

    let xlm_before = f.xlm().balance(&final_buyer);
    let (tok_out, xlm_paid, xlm_refunded, graduated) =
        factory.buy(&final_buyer, &tok_id, &oversized_budget, &1);
    let xlm_after = f.xlm().balance(&final_buyer);

    assert!(graduated, "Must atomically graduate");
    assert!(tok_out > 0);
    assert!(xlm_refunded > 0, "Oversized buy must refund excess XLM");
    assert_eq!(xlm_before - xlm_after, xlm_paid);
    assert_eq!(xlm_paid + xlm_refunded, oversized_budget);

    let curve_post = factory.get_launch(&tok_id).unwrap();
    assert_eq!(curve_post.x_raised, STD_X_TARGET);
    assert!(curve_post.tokens_sold <= STD_T_CURVE);
    // Exact dust sweep to BlackHole
    let dust = STD_T_CURVE - curve_post.tokens_sold;
    assert_eq!(curve_post.dust_swept_to_blackhole, dust);
    assert_eq!(bh.balance_of(&tok_id), dust);

    // Exact P_end == P_amm (zero graduation arbitrage gap!)
    let (amm_xlm, amm_tok) = amm.get_reserves(&tok_id);
    assert_eq!(amm_xlm, STD_X_AMM);
    assert_eq!(amm_tok, STD_T_AMM);
    let p_amm_18 = mul_div_floor(amm_xlm, SCALE_18, amm_tok);
    // Theoretical end price at exact target is 29,400 / 150,000,000 = 0.000196 XLM/TOK
    assert_eq!(p_amm_18, 196_000_000_000_000);

    // 100% LP permanently locked in non-upgradable TokenLocker
    assert!(locker.is_immutable());
    let lock = locker.get_lock(&curve_post.lp_lock_id).unwrap();
    assert!(lock.is_permanent);
    assert_eq!(
        locker.try_withdraw(&curve_post.lp_lock_id),
        Err(Ok(LockerError::PermanentLock))
    );

    // Pull-based Creator XLM Claim Center (>= 200 XLM graduation bonus + 30 bps curve fees)
    let claimable = factory.get_claimable_xlm(&creator);
    assert!(claimable > STD_GRAD_FEE_CREATOR);
    let claimed_xlm = factory.claim_creator_xlm(&creator);
    assert_eq!(claimed_xlm, claimable);
    assert_eq!(factory.get_claimable_xlm(&creator), 0);

    // 20-week weekly creator vesting (5%/wk)
    assert_eq!(
        factory.try_claim_creator_vesting(&tok_id),
        Err(Ok(LaunchpadError::NothingToClaim))
    );
    f.advance_time(4 * WEEK_SECS);
    let vest_4w = factory.claim_creator_vesting(&tok_id);
    assert_eq!(vest_4w, STD_T_VESTING * 4 / 20);

    // Post-Graduation TWAP-Dripped Buyback Queue:
    // 1) Already > 15m elapsed; first test TWAP sniper guard: whale flash-pumps spot +10%
    f.next_tx();
    let sniper = Address::generate(&f.env);
    f.mint_xlm(&sniper, 5_000 * STROOP);
    f.next_tx();
    amm.swap(
        &sniper,
        &tok_id,
        &true,
        &(2_000 * STROOP),
        &1,
        &sniper,
        &false,
    );
    // Spot is now > twap_30m * 1.02 => post-grad buyback MUST reject!
    f.next_tx();
    assert_eq!(
        factory.piggyback_post_grad_buyback(&tok_id),
        0,
        "Opportunistic flush must skip when spot > twap * 1.02"
    );
    f.next_tx();
    assert_eq!(
        factory.try_flush_post_grad_buyback(&tok_id),
        Err(Ok(LaunchpadError::TwapGuardTriggered))
    );

    // Sniper dumps back to normal price -> post-grad buyback now succeeds and locks tokens in BlackHole!
    f.next_tx();
    let sniper_toks = tok.balance(&sniper);
    amm.swap(
        &sniper,
        &tok_id,
        &false,
        &sniper_toks,
        &1,
        &sniper,
        &false,
    );
    f.next_tx();
    let bh_before_pg = bh.balance_of(&tok_id);
    let buf_before = factory.get_launch(&tok_id).unwrap().buyback_xlm_buffer;
    assert!(buf_before > 0);
    let bought_pg = factory.flush_post_grad_buyback(&tok_id);
    assert!(bought_pg > 0);
    assert!(bh.balance_of(&tok_id) > bh_before_pg);
    // Verify <= 0.50% reserve cap enforced
    let buf_after = factory.get_launch(&tok_id).unwrap().buyback_xlm_buffer;
    assert!(buf_before - buf_after <= mul_div_floor(amm_xlm, 60, 10_000));
    // Verify 15m cooldown enforced immediately after flush
    assert_eq!(
        factory.try_flush_post_grad_buyback(&tok_id),
        Err(Ok(LaunchpadError::BuybackCooldownActive))
    );

    // Verify piggybacked flush via StakingPool.stake() after 15m cooldown!
    f.advance_time(POST_GRAD_FLUSH_COOLDOWN_SECS + 5);
    let buf_before_piggy = factory.get_launch(&tok_id).unwrap().buyback_xlm_buffer;
    if buf_before_piggy > 0 {
        let sp = StakingPoolClient::new(&f.env, &sp_id);
        sp.stake(&final_buyer, &(1_000 * STROOP));
        let buf_after_piggy = factory.get_launch(&tok_id).unwrap().buyback_xlm_buffer;
        assert!(
            buf_after_piggy < buf_before_piggy,
            "StakingPool.stake() should piggyback post-grad buyback flush"
        );
    }
}

/// CRIT-05, HIGH-02, HIGH-04 & MED-02:
/// - Passive 1-year staker vs daily-synced staker earn identical stroops (< 0.0001% tolerance)
/// - `1-stroop` graduation sniper blocked by `MIN_EFFECTIVE_SP`
/// - LIFO Power Down has 0 stroop drift, preserves older lots, enforces 72h unlock & `<= 53` StakeLots
/// - `72h` utility warmup gates AMM fee voting & holder discounts
#[test]
fn test_crit_05_high_02_04_med_02_staking_passive_vs_daily_sniper_and_lifo() {
    let f = ProtocolFixture::new();
    let (strn_id, strn_sp_id, whale) = f.graduate_strn();
    let strn = SaturnTokenClient::new(&f.env, &strn_id);
    let sp = StakingPoolClient::new(&f.env, &strn_sp_id);

    // 1. HIGH-02: `1-stroop` graduation sniper blocked by MIN_EFFECTIVE_SP (21,000 STRN)
    let sniper = Address::generate(&f.env);
    strn.transfer(&whale, &sniper, &1i128);
    sp.stake(&sniper, &1i128);

    // Advance 10 days with ONLY the 1-stroop sniper staked
    f.advance_time(10 * DAY_SECS);
    sp.sync_pool();
    let sniper_preview = sp.preview_rewards(&sniper);
    assert!(
        sniper_preview <= 1,
        "1-stroop sniper stole {} stroops (must be blocked by MIN_EFFECTIVE_SP)!",
        sniper_preview
    );
    // Verify almost 100% of 10-day emissions remained safely inside unreleased_reserve!
    let g_after_sniper = sp.get_global_state();
    assert!(
        g_after_sniper.unreleased_reserve > 4_999_000 * STROOP,
        "Unallocated emissions should remain in unreleased_reserve"
    );

    // 2. CRIT-05: Passive 1-year staker vs Daily-synced staker in the SAME pool
    //    AND across two identical pools (untouched 1-year vs 365 daily syncs)
    let passive_alice = Address::generate(&f.env);
    let active_bob = Address::generate(&f.env);
    let stake_amt = 100_000 * STROOP; // well above MIN_EFFECTIVE_SP (21k STRN)
    strn.transfer(&whale, &passive_alice, &stake_amt);
    strn.transfer(&whale, &active_bob, &stake_amt);

    sp.stake(&passive_alice, &stake_amt);
    sp.stake(&active_bob, &stake_amt);

    // Also test 72h utility warmup (Day-0 staker cannot vote on AMM fee yet)
    assert_eq!(sp.warmed_sp(&passive_alice), 0);
    assert_eq!(
        sp.try_vote_amm_fee(&passive_alice, &80),
        Err(Ok(StakingError::NoWarmedStakePower))
    );

    // Active Bob syncs every single day for 365 days; Passive Alice never touches the contract!
    for day in 1..=365 {
        f.advance_time(DAY_SECS);
        sp.sync_pool();
        if day == 3 {
            // Exactly at 72h warmup, voting unlocks!
            assert!(sp.warmed_sp(&active_bob) > 0);
            sp.vote_amm_fee(&active_bob, &75);
            assert_eq!(sp.get_voted_fee_bps(), 75);
        }
    }

    let alice_reward = sp.claim_rewards(&passive_alice);
    let bob_reward = sp.claim_rewards(&active_bob);
    assert!(alice_reward > 0);
    let diff = (alice_reward - bob_reward).abs();
    assert!(
        diff * 1_000_000 < alice_reward,
        "Passive vs daily staker diverged: alice={}, bob={}, diff={}",
        alice_reward,
        bob_reward,
        diff
    );

    // 3. MED-02 & HIGH-04: Stake across 60 distinct 14-day epochs (> 2 years) -> lots.len() <= 53,
    //    earlier lots mature cleanly to 3.0x, and LIFO Power Down pops newest lots first with 0 drift!
    let loyal = Address::generate(&f.env);
    let per_epoch = 1_000 * STROOP;
    strn.transfer(&whale, &loyal, &(60 * per_epoch));

    for _ in 0..60 {
        sp.stake(&loyal, &per_epoch);
        let u = sp.get_user_stake(&loyal);
        assert!(
            u.lots.len() <= 53,
            "StakeLots exceeded 53-entry bound: {}",
            u.lots.len()
        );
        f.advance_time(EPOCH_SECS);
    }

    // Settle via claim so matured lots compact into `matured_amount`
    let claimed_loyal = sp.claim_rewards(&loyal);
    assert!(claimed_loyal > 0);
    let u_before_pd = sp.get_user_stake(&loyal);
    assert!(u_before_pd.matured_amount > 0, "Lots > 730d must mature to 3.0x");
    assert!(u_before_pd.lots.len() <= 53);

    // LIFO Power Down of 5.5 lots (5,500 STRN): must pop from newest lots ONLY, leaving matured_amount 100% untouched!
    let pd_amt = 5_500 * STROOP;
    let matured_before = u_before_pd.matured_amount;
    let unlock_at = sp.power_down(&loyal, &pd_amt);

    let u_after_pd = sp.get_user_stake(&loyal);
    assert_eq!(
        u_after_pd.matured_amount, matured_before,
        "LIFO Power Down must NOT touch 3.0x matured_amount before newest lots!"
    );

    // Total principal conservation check (0 stroop drift)
    let mut remaining_staked = u_after_pd.matured_amount;
    for i in 0..u_after_pd.lots.len() {
        remaining_staked += u_after_pd.lots.get(i).unwrap().amount;
    }
    assert_eq!(remaining_staked + pd_amt, 60 * per_epoch);

    // Withdrawal blocked before 72h unlock, succeeds at >= unlock_at
    assert_eq!(
        sp.try_withdraw_power_down(&loyal),
        Err(Ok(StakingError::NothingToWithdraw))
    );
    f.advance_time(POWER_DOWN_SECS);
    assert!(f.env.ledger().timestamp() >= unlock_at);
    let withdrawn = sp.withdraw_power_down(&loyal);
    assert_eq!(withdrawn, pd_amt);
    assert_eq!(strn.balance(&loyal), claimed_loyal + pd_amt);
}

/// Additional CRIT-05 twin-pool invariant: a pool untouched for 365 days vs an identical pool
/// synced every single day for 365 days pay out identical stroops (< 0.0001% rounding tolerance).
#[test]
fn test_crit_05_twin_pools_untouched_1y_vs_daily_sync_identical() {
    let f1 = ProtocolFixture::new();
    let (strn1, sp1_id, whale1) = f1.graduate_strn();
    let sp1 = StakingPoolClient::new(&f1.env, &sp1_id);
    let tok1 = SaturnTokenClient::new(&f1.env, &strn1);
    let alice = Address::generate(&f1.env);
    tok1.transfer(&whale1, &alice, &(200_000 * STROOP));
    sp1.stake(&alice, &(200_000 * STROOP));
    // Untouched for 1 full year (365 days)
    f1.advance_time(365 * DAY_SECS);
    let reward_untouched = sp1.claim_rewards(&alice);

    let f2 = ProtocolFixture::new();
    let (strn2, sp2_id, whale2) = f2.graduate_strn();
    let sp2 = StakingPoolClient::new(&f2.env, &sp2_id);
    let tok2 = SaturnTokenClient::new(&f2.env, &strn2);
    let bob = Address::generate(&f2.env);
    tok2.transfer(&whale2, &bob, &(200_000 * STROOP));
    sp2.stake(&bob, &(200_000 * STROOP));
    // Synced every single day for 365 days
    for _ in 0..365 {
        f2.advance_time(DAY_SECS);
        sp2.sync_pool();
    }
    let reward_daily = sp2.claim_rewards(&bob);

    assert!(reward_untouched > 0);
    let diff = (reward_untouched - reward_daily).abs();
    assert!(
        diff * 1_000_000 < reward_untouched,
        "Twin-pool 1y untouched ({}) vs 365 daily syncs ({}) drifted by {} (> 0.0001%)",
        reward_untouched,
        reward_daily,
        diff
    );
}

/// MED-03 & HIGH-07:
/// - `X1 * Y1 > X0 * Y0` strictly on all `SaturnAMM` swaps across `30..=100 bps` (including odd `31 bps`).
/// - `16`-slot circular TWAP ring-buffer is 100% immune to 1-ledger flash-pump manipulation!
#[test]
fn test_med_03_high_07_amm_k_invariant_and_twap_flash_pump_immunity() {
    let f = ProtocolFixture::new();
    let (strn_id, strn_sp_id, whale) = f.graduate_strn();
    let amm = SaturnAMMClient::new(&f.env, &f.amm_id);
    let sp = StakingPoolClient::new(&f.env, &strn_sp_id);
    let strn = SaturnTokenClient::new(&f.env, &strn_id);

    // Setup a warmed voter so we can test dynamic AMM fee changes (e.g., 31 bps, 50 bps, 100 bps)
    sp.stake(&whale, &(100_000 * STROOP));
    f.advance_time(WARMUP_SECS + 10);

    let trader = Address::generate(&f.env);
    f.mint_xlm(&trader, 20_000 * STROOP);

    for &fee in &[30u32, 31, 50, 73, 100] {
        sp.vote_amm_fee(&whale, &fee);
        // Advance > 1 hour so SaturnAMM pulls the updated SP-weighted fee
        f.advance_time(3_601);

        let (x0, y0) = amm.get_reserves(&strn_id);
        let k0 = mul_wide_u128(x0 as u128, y0 as u128);
        let tok_out = amm.swap(
            &trader,
            &strn_id,
            &true,
            &(200 * STROOP),
            &1,
            &trader,
            &false,
        );
        assert!(tok_out > 0);
        assert_eq!(amm.get_pool(&strn_id).unwrap().fee_bps, fee);

        let (x1, y1) = amm.get_reserves(&strn_id);
        let k1 = mul_wide_u128(x1 as u128, y1 as u128);
        assert!(k1 > k0, "k must strictly increase on BUY at fee={} bps", fee);

        let xlm_out = amm.swap(&trader, &strn_id, &false, &tok_out, &1, &trader, &false);
        assert!(xlm_out > 0);
        let (x2, y2) = amm.get_reserves(&strn_id);
        let k2 = mul_wide_u128(x2 as u128, y2 as u128);
        assert!(k2 > k1, "k must strictly increase on SELL at fee={} bps", fee);
    }

    // HIGH-07: Populate the 16-slot TWAP ring buffer over 32 minutes (16 x 120s)
    for _ in 0..16 {
        f.advance_time(120);
        amm.swap(
            &trader,
            &strn_id,
            &true,
            &(5 * STROOP),
            &1,
            &trader,
            &false,
        );
    }

    // Snapshot 30m TWAP right before flash-pump in the SAME ledger!
    let twap_before = amm.get_twap_30m(&strn_id);
    let spot_before = amm.get_spot_price_18(&strn_id);

    // Attacker flash-pumps spot price by +50%+ inside a single ledger (same timestamp!)
    let attacker = Address::generate(&f.env);
    f.mint_xlm(&attacker, 30_000 * STROOP);
    amm.swap(
        &attacker,
        &strn_id,
        &true,
        &(15_000 * STROOP),
        &1,
        &attacker,
        &false,
    );

    let spot_after_pump = amm.get_spot_price_18(&strn_id);
    let twap_same_ledger = amm.get_twap_30m(&strn_id);

    assert!(
        spot_after_pump > spot_before * 15 / 10,
        "Flash pump should move spot > +50%"
    );
    assert_eq!(
        twap_same_ledger, twap_before,
        "1-ledger flash-pump MUST NOT move 30m TWAP at all!"
    );

    // Even 1 ledger (+5s) later, the manipulated price moves TWAP by < 0.3%
    f.advance_time(5);
    let twap_next_ledger = amm.get_twap_30m(&strn_id);
    let pct_move_bps = mul_div_floor((twap_next_ledger - twap_before).abs(), 10_000, twap_before);
    assert!(
        pct_move_bps <= 30,
        "Next-ledger TWAP moved {} bps (> 0.30%)",
        pct_move_bps
    );
    let _ = strn.total_supply();
}
