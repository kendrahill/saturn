import { useMemo } from "react";
import { Flame, Lock, ShieldCheck, Sparkles, Zap } from "lucide-react";
import { formatStroops, STRN_TOTAL_SUPPLY } from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";

function MiniSparkline({ points, positive }: { points: number[]; positive: boolean }) {
  if (points.length < 2) return null;
  const min = Math.min(...points);
  const max = Math.max(...points);
  const span = max - min || 1;
  const w = 92;
  const h = 28;
  const coords = points
    .map((p, i) => {
      const x = (i / (points.length - 1)) * w;
      const y = h - ((p - min) / span) * (h - 4) - 2;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");

  return (
    <svg width={w} height={h} className="overflow-visible">
      <polyline
        fill="none"
        stroke={positive ? "#00d4a8" : "#fb7185"}
        strokeWidth="1.75"
        strokeLinecap="round"
        strokeLinejoin="round"
        points={coords}
      />
    </svg>
  );
}

export function ExplorerPage() {
  const {
    markets,
    searchQuery,
    xlmUsdPrice,
    feeRouterBufferXlm,
    setFeeRouterBufferXlm,
    setMarkets,
    setActiveSection,
    runSimulatedTwoStepTx,
  } = useSaturn();

  const strn = markets.find((m) => m.isStrn) ?? markets[0];
  const strnBlackHolePct = Number((strn.blackHoleStroops * 10_000n) / STRN_TOTAL_SUPPLY) / 100;

  // Reflector XLM/USD * 30m STRN/XLM TWAP => $25/day Spotlight cost in STRN
  const strnUsdTwap = strn.twap30mXlm * xlmUsdPrice;
  const spotlightStrnPerDay = strnUsdTwap > 0 ? 25 / strnUsdTwap : 0;

  const rows = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    return markets.filter(
      (m) =>
        !q ||
        m.symbol.toLowerCase().includes(q) ||
        m.name.toLowerCase().includes(q) ||
        m.tokenId.toLowerCase().includes(q),
    );
  }, [markets, searchQuery]);

  const handleFlushBuyback = async () => {
    await runSimulatedTwoStepTx("FeeRouter.flush_buyback() -> BlackHole", undefined, () => {
      const spent = feeRouterBufferXlm / 2n;
      const boughtStrn = (spent * 37n); // approx XLM -> STRN
      setFeeRouterBufferXlm((b) => b - spent);
      setMarkets((prev) =>
        prev.map((m) =>
          m.isStrn ? { ...m, blackHoleStroops: m.blackHoleStroops + boughtStrn } : m,
        ),
      );
    });
  };

  return (
    <div className="space-y-6">
      {/* Top KPI Row: BlackHole Counter + Self-Driving Buyback Buffer + Spotlight Oracle */}
      <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
        <div className="glass-card rounded-2xl p-5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>STRN Permanently Black-Holed</span>
            <Flame className="h-4 w-4 text-[#00d4a8]" />
          </div>
          <div className="font-mono-tabular mt-2 text-2xl font-bold text-white">
            {formatStroops(strn.blackHoleStroops, 0)}{" "}
            <span className="text-sm text-[#00d4a8]">STRN</span>
          </div>
          <div className="mt-1 flex items-center justify-between text-[11px] text-slate-400">
            <span>Immutable sink (0 upgrade/withdraw)</span>
            <span className="font-mono-tabular font-semibold text-[#00d4a8]">
              {strnBlackHolePct.toFixed(2)}% locked
            </span>
          </div>
        </div>

        <div className="glass-card rounded-2xl p-5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>FeeRouter Buyback Buffer (20% XLM)</span>
            <Zap className="h-4 w-4 text-[#00d4a8]" />
          </div>
          <div className="font-mono-tabular mt-2 text-2xl font-bold text-white">
            {formatStroops(feeRouterBufferXlm, 2)} <span className="text-sm text-slate-400">XLM</span>
          </div>
          <div className="mt-2 flex items-center justify-between gap-2">
            <span className="text-[10px] text-slate-500">
              Self-driving (&gt;=10m, &lt;=0.5% cap, 2% TWAP)
            </span>
            <button
              onClick={handleFlushBuyback}
              disabled={feeRouterBufferXlm <= 0n}
              className="rounded-lg border border-[#00d4a8]/40 bg-[#00d4a8]/10 px-2.5 py-1 text-[11px] font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/20 disabled:opacity-40"
            >
              Flush Now
            </button>
          </div>
        </div>

        <div className="glass-card rounded-2xl p-5">
          <div className="flex items-center justify-between text-xs text-slate-400">
            <span>Explorer Spotlight (24h Featured)</span>
            <Sparkles className="h-4 w-4 text-[#00d4a8]" />
          </div>
          <div className="font-mono-tabular mt-2 text-2xl font-bold text-white">
            $25 <span className="text-sm text-slate-400">/ day</span>
          </div>
          <div className="mt-1 text-[11px] text-slate-400">
            Live Oracle:{" "}
            <strong className="font-mono-tabular text-[#00d4a8]">
              {spotlightStrnPerDay.toLocaleString(undefined, { maximumFractionDigits: 0 })} STRN
            </strong>{" "}
            <span className="text-slate-500">(50% Foundation / 50% STRN Staking)</span>
          </div>
        </div>
      </div>

      {/* CoinMarketCap-style Market Table */}
      <div className="glass-card overflow-hidden rounded-2xl">
        <div className="flex items-center justify-between border-b border-white/[0.08] px-5 py-4">
          <div>
            <h2 className="font-display text-base font-bold text-white">Stellar Token Explorer</h2>
            <p className="text-xs text-slate-400">
              Live Soroban RPC reserves, verified BlackHole locks &amp; creator immutability badges
            </p>
          </div>
          <span className="rounded-lg bg-white/[0.05] px-2.5 py-1 text-[11px] text-slate-400">
            {rows.length} Markets
          </span>
        </div>

        <div className="overflow-x-auto">
          <table className="w-full text-left text-xs">
            <thead className="border-b border-white/[0.06] bg-white/[0.02] text-[11px] uppercase tracking-wider text-slate-500">
              <tr>
                <th className="px-5 py-3">#</th>
                <th className="px-4 py-3">Asset &amp; Trust Badges</th>
                <th className="px-4 py-3 text-right">Price (XLM / USD)</th>
                <th className="px-4 py-3 text-right">24h %</th>
                <th className="px-4 py-3 text-right">24h Volume</th>
                <th className="px-4 py-3 text-right">Black-Holed</th>
                <th className="px-4 py-3 text-center">Trend</th>
                <th className="px-5 py-3 text-right">Action</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-white/[0.06]">
              {rows.map((m, idx) => (
                <tr key={m.tokenId} className="transition hover:bg-white/[0.025]">
                  <td className="font-mono-tabular px-5 py-4 text-slate-500">{idx + 1}</td>
                  <td className="px-4 py-4">
                    <div className="flex items-center gap-3">
                      <div
                        className={`flex h-8 w-8 items-center justify-center rounded-lg font-display text-xs font-bold ${
                          m.isStrn ? "bg-[#00d4a8] text-[#04110d]" : "bg-white/[0.06] text-[#00d4a8]"
                        }`}
                      >
                        {m.symbol.slice(0, 3)}
                      </div>
                      <div>
                        <div className="flex items-center gap-1.5 font-semibold text-white">
                          <span>{m.name}</span>
                          <span className="font-mono-tabular text-slate-400">{m.symbol}</span>
                          {m.spotlightActive && (
                            <span className="rounded bg-[#00d4a8]/15 px-1.5 py-0.5 text-[9px] font-bold text-[#00d4a8]">
                              SPOTLIGHT
                            </span>
                          )}
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[10px]">
                          {m.isImmutable && (
                            <span className="inline-flex items-center gap-0.5 text-slate-400">
                              <ShieldCheck className="h-3 w-3 text-[#00d4a8]" /> Immutable Metadata
                            </span>
                          )}
                          {m.lpLockedPermanent && (
                            <span className="inline-flex items-center gap-0.5 text-emerald-300">
                              <Lock className="h-3 w-3" /> 100% LP Locked
                            </span>
                          )}
                        </div>
                      </div>
                    </div>
                  </td>
                  <td className="font-mono-tabular px-4 py-4 text-right">
                    <div className="font-medium text-white">{m.priceXlm.toFixed(m.isStrn ? 5 : 7)} XLM</div>
                    <div className="text-[10px] text-slate-500">
                      ${(m.priceXlm * xlmUsdPrice).toFixed(6)}
                    </div>
                  </td>
                  <td
                    className={`font-mono-tabular px-4 py-4 text-right font-semibold ${
                      m.change24hPct >= 0 ? "text-[#00d4a8]" : "text-rose-400"
                    }`}
                  >
                    {m.change24hPct >= 0 ? "+" : ""}
                    {m.change24hPct.toFixed(2)}%
                  </td>
                  <td className="font-mono-tabular px-4 py-4 text-right text-slate-300">
                    {m.volume24hXlm.toLocaleString()} XLM
                  </td>
                  <td className="font-mono-tabular px-4 py-4 text-right text-slate-300">
                    {formatStroops(m.blackHoleStroops, 0)}
                  </td>
                  <td className="px-4 py-4">
                    <div className="flex justify-center">
                      <MiniSparkline points={m.sparkline} positive={m.change24hPct >= 0} />
                    </div>
                  </td>
                  <td className="px-5 py-4 text-right">
                    <button
                      onClick={() => setActiveSection(m.graduated ? "swap" : "launchpad")}
                      className="rounded-lg border border-[#00d4a8]/40 bg-[#00d4a8]/10 px-3 py-1.5 text-[11px] font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/20"
                    >
                      {m.graduated ? "Swap" : "Curve"}
                    </button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
