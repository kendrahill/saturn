import { useMemo, useState } from "react";
import { ArrowDownUp, Droplets, Flame, Layers, ShieldCheck } from "lucide-react";
import {
  formatStroops,
  parseStroops,
  quoteAmmLaunchpadBuy,
  quoteAmmLaunchpadSell,
} from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";

export function SwapPage() {
  const { markets, setMarkets, holderDiscountPct, runSimulatedTwoStepTx } = useSaturn();
  const graduatedPools = useMemo(() => markets.filter((m) => m.graduated), [markets]);

  const [tab, setTab] = useState<"swap" | "liquidity">("swap");
  const [poolId, setPoolId] = useState<string>(graduatedPools[0]?.tokenId || "");
  const [xlmToToken, setXlmToToken] = useState(true);
  const [amountInput, setAmountInput] = useState("500");
  const [lpXlmInput, setLpXlmInput] = useState("1000");

  const pool = graduatedPools.find((p) => p.tokenId === poolId) ?? graduatedPools[0];
  const parsedIn = parseStroops(amountInput);

  const buyQuote = useMemo(() => {
    if (!pool || !xlmToToken || parsedIn <= 0n) return null;
    return quoteAmmLaunchpadBuy(
      pool.reserveXlm,
      pool.reserveTok,
      parsedIn,
      pool.ammFeeBps,
      holderDiscountPct,
    );
  }, [pool, xlmToToken, parsedIn, holderDiscountPct]);

  const sellQuote = useMemo(() => {
    if (!pool || xlmToToken || parsedIn <= 0n) return null;
    return quoteAmmLaunchpadSell(
      pool.reserveXlm,
      pool.reserveTok,
      parsedIn,
      pool.ammFeeBps,
      holderDiscountPct,
    );
  }, [pool, xlmToToken, parsedIn, holderDiscountPct]);

  if (!pool) return null;

  const handleSwap = async () => {
    if (xlmToToken && buyQuote) {
      await runSimulatedTwoStepTx(
        `SaturnAMM Swap ${formatStroops(buyQuote.userXlmPaid, 2)} XLM -> ${pool.symbol}`,
        undefined,
        () => {
          setMarkets((prev) =>
            prev.map((m) =>
              m.tokenId === pool.tokenId
                ? {
                    ...m,
                    reserveXlm: m.reserveXlm + (parsedIn - buyQuote.creatorXlm - buyQuote.routerXlm),
                    reserveTok:
                      m.reserveTok -
                      (buyQuote.userTokOut + buyQuote.stakingTok + buyQuote.blackholeTok),
                    blackHoleStroops: m.blackHoleStroops + buyQuote.blackholeTok,
                    fastReserve: m.fastReserve + buyQuote.stakingTok / 2n,
                    unreleasedReserve: m.unreleasedReserve + buyQuote.stakingTok / 2n,
                  }
                : m,
            ),
          );
        },
      );
    } else if (!xlmToToken && sellQuote) {
      await runSimulatedTwoStepTx(
        `SaturnAMM Swap ${formatStroops(parsedIn, 0)} ${pool.symbol} -> XLM`,
        undefined,
        () => {
          setMarkets((prev) =>
            prev.map((m) =>
              m.tokenId === pool.tokenId
                ? {
                    ...m,
                    reserveTok: m.reserveTok + (parsedIn - sellQuote.stakingTok - sellQuote.blackholeTok),
                    reserveXlm: m.reserveXlm - (sellQuote.userXlmOut + sellQuote.creatorXlm + sellQuote.routerXlm),
                    blackHoleStroops: m.blackHoleStroops + sellQuote.blackholeTok,
                  }
                : m,
            ),
          );
        },
      );
    }
  };

  return (
    <div className="mx-auto max-w-4xl space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="text-xs font-medium text-[#00d4a8]">
            Exact FEE_DENOM = 10,000,000 Two-Sided Algebra • 16-Slot 30m TWAP
          </div>
          <h1 className="font-display mt-1 text-2xl font-bold text-white">SaturnAMM</h1>
        </div>
        <div className="flex rounded-xl border border-white/[0.08] bg-[#0b0f17] p-1 text-xs">
          <button
            onClick={() => setTab("swap")}
            className={`rounded-lg px-4 py-1.5 font-semibold transition ${
              tab === "swap" ? "bg-[#00d4a8] text-[#04110d]" : "text-slate-400 hover:text-white"
            }`}
          >
            Swap
          </button>
          <button
            onClick={() => setTab("liquidity")}
            className={`rounded-lg px-4 py-1.5 font-semibold transition ${
              tab === "liquidity" ? "bg-[#00d4a8] text-[#04110d]" : "text-slate-400 hover:text-white"
            }`}
          >
            Liquidity Pools
          </button>
        </div>
      </div>

      {/* Pool Selector */}
      <div className="flex flex-wrap gap-2">
        {graduatedPools.map((p) => (
          <button
            key={p.tokenId}
            onClick={() => setPoolId(p.tokenId)}
            className={`rounded-xl border px-3.5 py-2 text-xs font-semibold transition ${
              p.tokenId === pool.tokenId
                ? "border-[#00d4a8]/60 bg-[#00d4a8]/12 text-[#00d4a8]"
                : "border-white/[0.08] bg-[#0b0f17] text-slate-300 hover:border-white/20"
            }`}
          >
            {p.symbol} / XLM • {(p.ammFeeBps / 100).toFixed(2)}% SP-Voted
          </button>
        ))}
      </div>

      {tab === "swap" ? (
        <div className="grid grid-cols-1 gap-6 lg:grid-cols-12">
          <div className="glass-card space-y-4 rounded-2xl p-5 lg:col-span-7">
            <div className="rounded-xl border border-white/[0.08] bg-[#06080d] p-4">
              <div className="flex items-center justify-between text-xs text-slate-400">
                <span>You Pay</span>
                <span className="font-mono-tabular font-semibold text-white">
                  {xlmToToken ? "XLM" : pool.symbol}
                </span>
              </div>
              <input
                value={amountInput}
                onChange={(e) => setAmountInput(e.target.value)}
                className="font-mono-tabular mt-2 w-full bg-transparent text-2xl font-bold text-white focus:outline-none"
              />
            </div>

            <div className="flex justify-center">
              <button
                onClick={() => setXlmToToken((v) => !v)}
                className="rounded-xl border border-white/10 bg-[#0b0f17] p-2.5 text-[#00d4a8] transition hover:border-[#00d4a8]/50"
              >
                <ArrowDownUp className="h-4 w-4" />
              </button>
            </div>

            <div className="rounded-xl border border-white/[0.08] bg-[#06080d] p-4">
              <div className="flex items-center justify-between text-xs text-slate-400">
                <span>You Receive (Net After Two-Sided Fees)</span>
                <span className="font-mono-tabular font-semibold text-[#00d4a8]">
                  {xlmToToken ? pool.symbol : "XLM"}
                </span>
              </div>
              <div className="font-mono-tabular mt-2 text-2xl font-bold text-[#00d4a8]">
                {xlmToToken
                  ? buyQuote
                    ? formatStroops(buyQuote.userTokOut, 4)
                    : "0"
                  : sellQuote
                    ? formatStroops(sellQuote.userXlmOut, 4)
                    : "0"}
              </div>
            </div>

            <button
              onClick={handleSwap}
              disabled={xlmToToken ? !buyQuote : !sellQuote}
              className="saturn-cta w-full rounded-xl py-3.5 text-sm"
            >
              Swap {xlmToToken ? `XLM -> ${pool.symbol}` : `${pool.symbol} -> XLM`}
            </button>
          </div>

          {/* Real-Time Two-Sided Fee Routing & TWAP Audit Panel */}
          <div className="glass-card space-y-4 rounded-2xl p-5 text-xs lg:col-span-5">
            <div className="flex items-center justify-between">
              <span className="font-display text-sm font-bold text-white">Exact Fee Routing</span>
              <span className="font-mono-tabular rounded-md bg-[#00d4a8]/15 px-2 py-0.5 text-[11px] font-semibold text-[#00d4a8]">
                {(pool.ammFeeBps / 100).toFixed(2)}% Total
              </span>
            </div>

            <div className="space-y-2.5 text-[11px]">
              <div className="flex items-center justify-between text-slate-400">
                <span className="flex items-center gap-1.5">
                  <Droplets className="h-3.5 w-3.5 text-sky-400" /> Pool LPs (50% of fee)
                </span>
                <span className="font-mono-tabular text-slate-200">Compounds in k</span>
              </div>
              <div className="flex items-center justify-between text-slate-400">
                <span className="flex items-center gap-1.5">
                  <Layers className="h-3.5 w-3.5 text-[#00d4a8]" /> StakingPool (12.5% SEP-41 push)
                </span>
                <span className="font-mono-tabular text-[#00d4a8]">
                  {xlmToToken
                    ? buyQuote
                      ? `${formatStroops(buyQuote.stakingTok, 2)} ${pool.symbol}`
                      : "0"
                    : sellQuote
                      ? `${formatStroops(sellQuote.stakingTok, 2)} ${pool.symbol}`
                      : "0"}
                </span>
              </div>
              <div className="flex items-center justify-between text-slate-400">
                <span className="flex items-center gap-1.5">
                  <Flame className="h-3.5 w-3.5 text-[#00d4a8]" /> BlackHole Sink (12.5% permanent)
                </span>
                <span className="font-mono-tabular text-[#00d4a8]">
                  {xlmToToken
                    ? buyQuote
                      ? `${formatStroops(buyQuote.blackholeTok, 2)} ${pool.symbol}`
                      : "0"
                    : sellQuote
                      ? `${formatStroops(sellQuote.blackholeTok, 2)} ${pool.symbol}`
                      : "0"}
                </span>
              </div>
              <div className="flex items-center justify-between text-slate-400">
                <span>Creator Pull Vault (12.5% XLM)</span>
                <span className="font-mono-tabular text-slate-200">
                  {xlmToToken
                    ? buyQuote
                      ? `${formatStroops(buyQuote.creatorXlm, 4)} XLM`
                      : "0"
                    : sellQuote
                      ? `${formatStroops(sellQuote.creatorXlm, 4)} XLM`
                      : "0"}
                </span>
              </div>
              <div className="flex items-center justify-between text-slate-400">
                <span>FeeRouter 80/20 (12.5% XLM)</span>
                <span className="font-mono-tabular text-slate-200">
                  {xlmToToken
                    ? buyQuote
                      ? `${formatStroops(buyQuote.routerXlm, 4)} XLM`
                      : "0"
                    : sellQuote
                      ? `${formatStroops(sellQuote.routerXlm, 4)} XLM`
                      : "0"}
                </span>
              </div>
            </div>

            {holderDiscountPct > 0 && (
              <div className="flex items-center gap-2 rounded-xl border border-[#00d4a8]/30 bg-[#00d4a8]/10 p-3 text-[11px] text-[#00d4a8]">
                <ShieldCheck className="h-4 w-4 shrink-0" />
                <span>
                  -{holderDiscountPct}% holder discount applied strictly to FeeRouter&apos;s XLM share
                  (LP, StakingPool, BlackHole &amp; Creator shares never shrink).
                </span>
              </div>
            )}

            <div className="border-t border-white/[0.08] pt-3 font-mono-tabular text-[11px] text-slate-400">
              <div className="flex justify-between">
                <span>30-Min TWAP Oracle</span>
                <span className="text-slate-200">{pool.twap30mXlm.toFixed(6)} XLM</span>
              </div>
              <div className="mt-1 flex justify-between">
                <span>Pool Reserves</span>
                <span className="text-slate-200">{formatStroops(pool.reserveXlm, 0)} XLM</span>
              </div>
            </div>
          </div>
        </div>
      ) : (
        <div className="glass-card max-w-xl space-y-4 rounded-2xl p-5">
          <h3 className="font-display text-base font-bold text-white">
            Provide Liquidity to {pool.symbol} / XLM
          </h3>
          <p className="text-xs text-slate-400">
            LPs earn 50% of every SP-voted swap fee (`{(pool.ammFeeBps / 200).toFixed(3)}%`) compounded
            directly into constant-product reserves ($X_1 Y_1 &gt; X_0 Y_0$).
          </p>
          <div>
            <label className="text-xs text-slate-400">Deposit XLM</label>
            <input
              value={lpXlmInput}
              onChange={(e) => setLpXlmInput(e.target.value)}
              className="font-mono-tabular mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3.5 py-2.5 text-sm text-white focus:border-[#00d4a8] focus:outline-none"
            />
          </div>
          <button
            onClick={() =>
              runSimulatedTwoStepTx(`Add Liquidity ${lpXlmInput} XLM to ${pool.symbol}/XLM`)
            }
            className="saturn-cta w-full rounded-xl py-3 text-xs"
          >
            Add Balanced Liquidity
          </button>
        </div>
      )}
    </div>
  );
}
