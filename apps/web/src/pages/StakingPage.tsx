import { useMemo, useState } from "react";
import { Clock, Layers, ShieldCheck, Sliders, TrendingUp, Unlock, Vote } from "lucide-react";
import {
  computeLotMultiplier,
  formatStroops,
  parseStroops,
  POWER_DOWN_SECS,
  WARMUP_SECS,
} from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";

export function StakingPage() {
  const {
    markets,
    stakingPositions,
    setStakingPositions,
    warmedStrnSp,
    holderDiscountPct,
    runSimulatedTwoStepTx,
  } = useSaturn();

  const [selectedSymbol, setSelectedSymbol] = useState("STRN");
  const [stakeInput, setStakeInput] = useState("2500");
  const [powerDownInput, setPowerDownInput] = useState("1000");
  const [feeVoteSlider, setFeeVoteSlider] = useState(50);
  const [fundXlmInput, setFundXlmInput] = useState("100");
  const [simulateColdRestore, setSimulateColdRestore] = useState(false);

  const pos = stakingPositions.find((p) => p.symbol === selectedSymbol) ?? stakingPositions[0];
  const market = markets.find((m) => m.symbol === pos.symbol) ?? markets[0];
  const nowSecs = Math.floor(Date.now() / 1000);

  const totalStaked = useMemo(() => {
    return pos.maturedAmount + pos.lots.reduce((acc, l) => acc + l.amount, 0n);
  }, [pos]);

  const totalSp = useMemo(() => {
    let sp = pos.maturedAmount * 3n;
    for (const lot of pos.lots) {
      const mScaled = BigInt(Math.floor(computeLotMultiplier(nowSecs - lot.stakedAt) * 10_000));
      sp += (lot.amount * mScaled) / 10_000n;
    }
    return sp;
  }, [pos, nowSecs]);

  // Preview which lots LIFO Power Down pops first (newest lots first, 3.0x matured strictly last!)
  const lifoPreview = useMemo(() => {
    let rem = parseStroops(powerDownInput);
    const popped: Array<{ label: string; amount: bigint; mult: string }> = [];
    for (let i = pos.lots.length - 1; i >= 0 && rem > 0n; i--) {
      const lot = pos.lots[i];
      const take = rem < lot.amount ? rem : lot.amount;
      const mult = computeLotMultiplier(nowSecs - lot.stakedAt).toFixed(2);
      popped.push({ label: `Epoch #${lot.epoch} (Newest)`, amount: take, mult: `${mult}x` });
      rem -= take;
    }
    if (rem > 0n && pos.maturedAmount > 0n) {
      const take = rem < pos.maturedAmount ? rem : pos.maturedAmount;
      popped.push({ label: "Matured 3.0x Vault (Last)", amount: take, mult: "3.00x" });
    }
    return popped;
  }, [pos, powerDownInput, nowSecs]);

  const handleStake = async () => {
    const amt = parseStroops(stakeInput);
    if (amt <= 0n) return;
    await runSimulatedTwoStepTx(
      `Stake ${formatStroops(amt, 0)} ${pos.symbol} (Pre-Transfer sync_pool)`,
      { triggerColdRestore: simulateColdRestore },
      () => {
        const curEpoch = Math.floor(nowSecs / 1_209_600);
        setStakingPositions((prev) =>
          prev.map((p) => {
            if (p.symbol !== pos.symbol) return p;
            const last = p.lots[p.lots.length - 1];
            const nextLots =
              last && last.epoch === curEpoch
                ? [
                    ...p.lots.slice(0, -1),
                    { ...last, amount: last.amount + amt, stakedAt: nowSecs },
                  ]
                : [...p.lots, { epoch: curEpoch, amount: amt, stakedAt: nowSecs }];
            return { ...p, lots: nextLots };
          }),
        );
      },
    );
  };

  const handleClaim = async () => {
    if (pos.pendingRewards <= 0n) return;
    await runSimulatedTwoStepTx(
      `Claim ${formatStroops(pos.pendingRewards, 2)} ${pos.symbol} Rewards`,
      { triggerColdRestore: simulateColdRestore },
      () => {
        setStakingPositions((prev) =>
          prev.map((p) => (p.symbol === pos.symbol ? { ...p, pendingRewards: 0n } : p)),
        );
      },
    );
  };

  const handlePowerDown = async () => {
    const amt = parseStroops(powerDownInput);
    if (amt <= 0n || amt > totalStaked) return;
    await runSimulatedTwoStepTx(
      `3-Day LIFO Power Down ${formatStroops(amt, 0)} ${pos.symbol}`,
      undefined,
      () => {
        setStakingPositions((prev) =>
          prev.map((p) => {
            if (p.symbol !== pos.symbol) return p;
            let rem = amt;
            const nextLots = [...p.lots];
            while (rem > 0n && nextLots.length > 0) {
              const last = nextLots[nextLots.length - 1];
              if (rem >= last.amount) {
                rem -= last.amount;
                nextLots.pop();
              } else {
                nextLots[nextLots.length - 1] = { ...last, amount: last.amount - rem };
                rem = 0n;
              }
            }
            const nextMatured = rem > 0n ? p.maturedAmount - rem : p.maturedAmount;
            return {
              ...p,
              maturedAmount: nextMatured,
              lots: nextLots,
              pendingPowerDowns: [
                ...p.pendingPowerDowns,
                { amount: amt, unlockAt: nowSecs + POWER_DOWN_SECS },
              ],
            };
          }),
        );
      },
    );
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="text-xs font-medium text-[#00d4a8]">
            Dual-Accumulator 1.0x -&gt; 3.0x Linear Boost • 12%/yr + 3.33%/day Exponential Streams
          </div>
          <h1 className="font-display mt-1 text-2xl font-bold text-white">Staking &amp; SP Engine</h1>
        </div>
        <div className="flex items-center gap-2">
          {stakingPositions.map((p) => (
            <button
              key={p.symbol}
              onClick={() => {
                setSelectedSymbol(p.symbol);
                setFeeVoteSlider(p.votedFeeBps || 50);
              }}
              className={`rounded-xl border px-3.5 py-2 text-xs font-semibold transition ${
                p.symbol === pos.symbol
                  ? "border-[#00d4a8]/60 bg-[#00d4a8]/12 text-[#00d4a8]"
                  : "border-white/[0.08] bg-[#0b0f17] text-slate-300"
              }`}
            >
              {p.symbol} Pool
            </button>
          ))}
        </div>
      </div>

      {/* Top Metrics */}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-4">
        <div className="glass-card rounded-2xl p-4">
          <div className="text-[11px] text-slate-400">Your Staked Principal</div>
          <div className="font-mono-tabular mt-1.5 text-xl font-bold text-white">
            {formatStroops(totalStaked, 0)} <span className="text-xs text-slate-400">{pos.symbol}</span>
          </div>
          <div className="mt-1 text-[10px] text-slate-500">
            {pos.lots.length} / 53 bi-weekly epoch lots
          </div>
        </div>
        <div className="glass-card rounded-2xl p-4">
          <div className="text-[11px] text-slate-400">Live Stake Power (SP)</div>
          <div className="font-mono-tabular mt-1.5 text-xl font-bold text-[#00d4a8]">
            {formatStroops(totalSp, 0)} SP
          </div>
          <div className="mt-1 text-[10px] text-slate-400">
            Avg Boost:{" "}
            <strong className="font-mono-tabular text-slate-200">
              {totalStaked > 0n ? (Number(totalSp) / Number(totalStaked)).toFixed(2) : "1.00"}x
            </strong>
          </div>
        </div>
        <div className="glass-card rounded-2xl p-4">
          <div className="text-[11px] text-slate-400">Claimable Rewards (O(1) Pull)</div>
          <div className="font-mono-tabular mt-1.5 text-xl font-bold text-white">
            {formatStroops(pos.pendingRewards, 2)}{" "}
            <span className="text-xs text-[#00d4a8]">{pos.symbol}</span>
          </div>
          <button
            onClick={handleClaim}
            disabled={pos.pendingRewards <= 0n}
            className="mt-2 w-full rounded-lg bg-[#00d4a8]/15 py-1 text-[11px] font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/25 disabled:opacity-40"
          >
            Claim Rewards
          </button>
        </div>
        <div className="glass-card rounded-2xl p-4">
          <div className="flex items-center justify-between text-[11px] text-slate-400">
            <span>Utility Warmed STRN SP</span>
            <ShieldCheck className="h-3.5 w-3.5 text-[#00d4a8]" />
          </div>
          <div className="font-mono-tabular mt-1.5 text-xl font-bold text-white">
            {formatStroops(warmedStrnSp, 0)} SP
          </div>
          <div className="mt-1 text-[10px] text-[#00d4a8]">
            Active Discount: -{holderDiscountPct}% (72h lot age verified)
          </div>
        </div>
      </div>

      {/* Main Grid: Stake + LIFO Power Down + Epoch Lots + AMM Fee Vote */}
      <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
        {/* Stake & LIFO Power Down Controls */}
        <div className="space-y-4 xl:col-span-5">
          <div className="glass-card space-y-3 rounded-2xl p-5">
            <div className="flex items-center justify-between">
              <h2 className="font-display text-sm font-bold text-white">Stake {pos.symbol}</h2>
              <span className="font-mono-tabular text-[11px] text-[#00d4a8]">
                Est. {market.stakingAprPct.toFixed(1)}% APR
              </span>
            </div>
            <input
              value={stakeInput}
              onChange={(e) => setStakeInput(e.target.value)}
              className="font-mono-tabular w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3.5 py-2.5 text-sm font-semibold text-white focus:border-[#00d4a8] focus:outline-none"
            />
            <label className="flex items-center gap-2 text-[11px] text-slate-400">
              <input
                type="checkbox"
                checked={simulateColdRestore}
                onChange={(e) => setSimulateColdRestore(e.target.checked)}
                className="accent-[#00d4a8]"
              />
              <span>Test 2-tx cold-state RestoreFootprintOp UX</span>
            </label>
            <button onClick={handleStake} className="saturn-cta w-full rounded-xl py-2.5 text-xs">
              Stake {pos.symbol} (Day-0 1.0x Yield Immediate)
            </button>
          </div>

          {/* 3-Day LIFO Power Down */}
          <div className="glass-card space-y-3 rounded-2xl p-5">
            <div className="flex items-center justify-between">
              <h2 className="font-display flex items-center gap-1.5 text-sm font-bold text-white">
                <Unlock className="h-4 w-4 text-amber-400" />
                <span>3-Day LIFO Power Down</span>
              </h2>
              <span className="text-[10px] text-slate-400">Newest-Lots-First (0 Drift)</span>
            </div>
            <input
              value={powerDownInput}
              onChange={(e) => setPowerDownInput(e.target.value)}
              className="font-mono-tabular w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3.5 py-2.5 text-sm font-semibold text-white focus:border-amber-400 focus:outline-none"
            />
            <div className="space-y-1.5 rounded-xl bg-[#06080d]/90 p-3 text-[11px]">
              <div className="text-[10px] font-semibold uppercase tracking-wider text-slate-500">
                Exact LIFO Pop Preview
              </div>
              {lifoPreview.map((item, idx) => (
                <div key={idx} className="flex justify-between font-mono-tabular">
                  <span className="text-slate-300">{item.label}</span>
                  <span className="text-amber-300">
                    -{formatStroops(item.amount, 0)} ({item.mult})
                  </span>
                </div>
              ))}
            </div>
            <button
              onClick={handlePowerDown}
              className="w-full rounded-xl border border-amber-400/40 bg-amber-400/10 py-2.5 text-xs font-semibold text-amber-300 transition hover:bg-amber-400/20"
            >
              Start 72h LIFO Power Down
            </button>

            {pos.pendingPowerDowns.length > 0 && (
              <div className="space-y-1.5 border-t border-white/[0.08] pt-3 text-[11px]">
                <div className="text-slate-400">
                  Pending Power Downs ({pos.pendingPowerDowns.length} / 8 slots)
                </div>
                {pos.pendingPowerDowns.map((pd, i) => {
                  const hoursLeft = Math.max(0, Math.ceil((pd.unlockAt - nowSecs) / 3600));
                  return (
                    <div
                      key={i}
                      className="flex items-center justify-between rounded-lg bg-white/[0.03] px-3 py-2"
                    >
                      <span className="font-mono-tabular text-white">
                        {formatStroops(pd.amount, 0)} {pos.symbol}
                      </span>
                      <span className="flex items-center gap-1 text-slate-400">
                        <Clock className="h-3 w-3" /> {hoursLeft}h left
                      </span>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
        </div>

        {/* Right Column: 14-Day Epoch Lots + Perpetual Decay Reserves + AMM Fee Voter */}
        <div className="space-y-4 xl:col-span-7">
          <div className="glass-card rounded-2xl p-5">
            <h2 className="font-display flex items-center gap-2 text-sm font-bold text-white">
              <Layers className="h-4 w-4 text-[#00d4a8]" />
              <span>Your 14-Day Epoch StakeLots (Bounded &lt;= 53)</span>
            </h2>
            <div className="mt-3 space-y-2">
              {pos.maturedAmount > 0n && (
                <div className="flex items-center justify-between rounded-xl border border-[#00d4a8]/30 bg-[#00d4a8]/[0.06] px-4 py-3 text-xs">
                  <div>
                    <div className="font-semibold text-[#00d4a8]">Matured 2-Year Vault (Permanent 3.00x)</div>
                    <div className="text-[10px] text-slate-400">Touched strictly LAST on LIFO Power Down</div>
                  </div>
                  <div className="font-mono-tabular text-right">
                    <div className="font-bold text-white">{formatStroops(pos.maturedAmount, 0)} {pos.symbol}</div>
                    <div className="text-[11px] text-[#00d4a8]">
                      {formatStroops(pos.maturedAmount * 3n, 0)} SP
                    </div>
                  </div>
                </div>
              )}

              {pos.lots.map((lot) => {
                const ageSecs = Math.max(0, nowSecs - lot.stakedAt);
                const mult = computeLotMultiplier(ageSecs);
                const warmed = ageSecs >= WARMUP_SECS;
                const warmupHrsLeft = Math.ceil((WARMUP_SECS - ageSecs) / 3600);
                return (
                  <div
                    key={`${lot.epoch}-${lot.stakedAt}`}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-white/[0.07] bg-[#06080d]/85 px-4 py-3 text-xs"
                  >
                    <div>
                      <div className="flex items-center gap-2 font-medium text-white">
                        <span className="font-mono-tabular">Epoch #{lot.epoch}</span>
                        <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono-tabular text-[10px] text-[#00d4a8]">
                          {mult.toFixed(3)}x
                        </span>
                        {warmed ? (
                          <span className="text-[10px] text-emerald-400">Utility Warmed (&gt;=72h)</span>
                        ) : (
                          <span className="text-[10px] text-amber-300">
                            Yield Active • Utility Warmup {warmupHrsLeft}h left
                          </span>
                        )}
                      </div>
                      <div className="mt-0.5 text-[10px] text-slate-500">
                        Age: {(ageSecs / 86_400).toFixed(1)} / 730 days
                      </div>
                    </div>
                    <div className="font-mono-tabular text-right font-semibold text-white">
                      {formatStroops(lot.amount, 0)} {pos.symbol}
                    </div>
                  </div>
                );
              })}
            </div>
          </div>

          {/* Pool Reserves + AMM Fee Voter + External App Revenue Funding */}
          <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
            <div className="glass-card space-y-3 rounded-2xl p-5">
              <div className="flex items-center justify-between">
                <h3 className="font-display flex items-center gap-1.5 text-sm font-bold text-white">
                  <Sliders className="h-4 w-4 text-[#00d4a8]" />
                  <span>SP-Weighted AMM Fee Vote</span>
                </h3>
                <span className="font-mono-tabular text-sm font-bold text-[#00d4a8]">
                  {(feeVoteSlider / 100).toFixed(2)}%
                </span>
              </div>
              <p className="text-[11px] text-slate-400">
                Requires &gt;= 72h warmed SP. SaturnAMM pulls the clamped average (30–100 bps) at most once/hour.
              </p>
              <input
                type="range"
                min={30}
                max={100}
                value={feeVoteSlider}
                onChange={(e) => setFeeVoteSlider(Number(e.target.value))}
                className="w-full accent-[#00d4a8]"
              />
              <button
                onClick={() =>
                  runSimulatedTwoStepTx(`Vote ${feeVoteSlider} bps on ${pos.symbol}/XLM AMM Pool`)
                }
                className="w-full rounded-xl border border-[#00d4a8]/40 bg-[#00d4a8]/10 py-2 text-xs font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/20"
              >
                Submit Fee Vote ({feeVoteSlider} bps)
              </button>
            </div>

            <div className="glass-card space-y-3 rounded-2xl p-5">
              <div className="flex items-center justify-between">
                <h3 className="font-display flex items-center gap-1.5 text-sm font-bold text-white">
                  <TrendingUp className="h-4 w-4 text-[#00d4a8]" />
                  <span>Fund Rewards via XLM</span>
                </h3>
              </div>
              <p className="text-[11px] text-slate-400">
                Calls <code className="text-slate-200">fund_rewards_xlm()</code>: swaps on SaturnAMM
                and splits 50% Fast Stream (3.33%/d) + 50% Perpetual (12%/yr).
              </p>
              <input
                value={fundXlmInput}
                onChange={(e) => setFundXlmInput(e.target.value)}
                className="font-mono-tabular w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white focus:border-[#00d4a8] focus:outline-none"
              />
              <button
                onClick={() =>
                  runSimulatedTwoStepTx(`fund_rewards_xlm(${fundXlmInput} XLM -> ${pos.symbol} Pool)`)
                }
                className="w-full rounded-xl border border-white/15 bg-white/[0.05] py-2 text-xs font-semibold text-white hover:border-[#00d4a8]/40 hover:text-[#00d4a8]"
              >
                Buy &amp; Drip {fundXlmInput} XLM Into Pool
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* SaturnDAO Governance Proposals Section */}
      <div className="glass-card rounded-2xl p-6">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Vote className="h-4 w-4 text-[#00d4a8]" />
              <span>SaturnDAO Proposals (STRN SP Snapshot Voting)</span>
            </h2>
            <p className="mt-0.5 text-xs text-slate-400">
              Requires &gt;= 10,000 warmed SP (&gt;= 72h) + 250 STRN refundable deposit. Voting locks{" "}
              <code className="text-slate-200">power_down()</code> until proposal end and enforces{" "}
              <code className="text-slate-200">lot.staked_at &lt; created_at</code>.
            </p>
          </div>
          <button
            onClick={() => runSimulatedTwoStepTx("SaturnDAO.create_proposal() (250 STRN deposit)")}
            className="saturn-cta rounded-xl px-4 py-2 text-xs"
          >
            New Proposal (250 STRN)
          </button>
        </div>

        <div className="mt-4 grid grid-cols-1 gap-4 md:grid-cols-2">
          {[
            {
              id: 1,
              title: "SIP-01: Keep 100% of FeeRouter 20% XLM Share on Buy & BlackHole",
              forPct: 91.4,
              endsIn: "2d 14h",
              status: "Active Voting",
            },
            {
              id: 2,
              title: "SIP-02: Add Verified USDC/XLM Standard Pool Spotlight Integration",
              forPct: 84.2,
              endsIn: "Finalized • Passed",
              status: "Implemented",
            },
          ].map((prop) => (
            <div
              key={prop.id}
              className="rounded-xl border border-white/[0.08] bg-[#06080d]/85 p-4 text-xs"
            >
              <div className="flex items-center justify-between">
                <span className="rounded bg-[#00d4a8]/15 px-2 py-0.5 text-[10px] font-semibold text-[#00d4a8]">
                  {prop.status}
                </span>
                <span className="font-mono-tabular text-[11px] text-slate-400">{prop.endsIn}</span>
              </div>
              <div className="mt-2 font-semibold text-white">{prop.title}</div>
              <div className="mt-3 h-1.5 overflow-hidden rounded-full bg-white/[0.08]">
                <div className="h-full bg-[#00d4a8]" style={{ width: `${prop.forPct}%` }} />
              </div>
              <div className="mt-2 flex items-center justify-between text-[11px]">
                <span className="font-mono-tabular text-[#00d4a8]">{prop.forPct}% For</span>
                {prop.status === "Active Voting" && (
                  <div className="flex gap-2">
                    <button
                      onClick={() => runSimulatedTwoStepTx(`SaturnDAO.vote(SIP-${prop.id}, FOR)`)}
                      className="rounded-lg bg-[#00d4a8]/15 px-2.5 py-1 font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/25"
                    >
                      Vote For
                    </button>
                    <button
                      onClick={() => runSimulatedTwoStepTx(`SaturnDAO.vote(SIP-${prop.id}, AGAINST)`)}
                      className="rounded-lg bg-rose-500/15 px-2.5 py-1 font-semibold text-rose-300 hover:bg-rose-500/25"
                    >
                      Against
                    </button>
                  </div>
                )}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
