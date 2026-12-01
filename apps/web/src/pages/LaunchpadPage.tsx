import { useMemo, useState } from "react";
import {
  Flame,
  Lock,
  Pin,
  Plus,
  Rocket,
  ShieldCheck,
  Sparkles,
  Upload,
  X,
} from "lucide-react";
import {
  formatStroops,
  LAUNCH_CREATION_FEE_XLM,
  MAX_TOKEN_ICON_BYTES,
  parseStroops,
  quoteCurveBuy,
  quoteCurveSell,
  STD_T_CURVE,
  STD_TOTAL_SUPPLY,
  STD_X0,
  STD_X_TARGET,
  STD_Y0,
  STROOP,
} from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";
import type { SaturnTokenMarket } from "../data/protocolState";

export function LaunchpadPage() {
  const {
    markets,
    setMarkets,
    searchQuery,
    holderDiscountPct,
    setActiveSection,
    runSimulatedTwoStepTx,
    walletAddress,
  } = useSaturn();

  const [selectedTokenId, setSelectedTokenId] = useState<string>(markets[1]?.tokenId || markets[0].tokenId);
  const [tradeSide, setTradeSide] = useState<"buy" | "sell">("buy");
  const [amountInput, setAmountInput] = useState<string>("250");
  const [createOpen, setCreateOpen] = useState(false);

  // Two-stage R2 -> Soroban TX -> Arweave modal state
  const [newName, setNewName] = useState("");
  const [newSymbol, setNewSymbol] = useState("");
  const [newTagline, setNewTagline] = useState("");
  const [stagedFile, setStagedFile] = useState<{
    name: string;
    sizeBytes: number;
    sha256: string;
    arweaveUri?: string;
  } | null>(null);
  const [stageError, setStageError] = useState<string | null>(null);
  const [stagingBusy, setStagingBusy] = useState(false);

  // Sort: STRN permanently pinned #1, followed by active bonding curves, then graduated launches
  const orderedMarkets = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const filtered = q
      ? markets.filter(
          (m) =>
            m.symbol.toLowerCase().includes(q) ||
            m.name.toLowerCase().includes(q) ||
            m.tokenId.toLowerCase().includes(q),
        )
      : markets;
    return [...filtered].sort((a, b) => {
      if (a.isStrn) return -1;
      if (b.isStrn) return 1;
      if (a.graduated !== b.graduated) return a.graduated ? 1 : -1;
      return Number(b.xRaised - a.xRaised);
    });
  }, [markets, searchQuery]);

  const selected = markets.find((m) => m.tokenId === selectedTokenId) ?? markets[1] ?? markets[0];
  const parsedAmount = parseStroops(amountInput);

  const buyQuote = useMemo(() => {
    if (selected.graduated || tradeSide !== "buy" || parsedAmount <= 0n) return null;
    return quoteCurveBuy(
      selected.xCur,
      selected.yCur,
      selected.xRaised,
      selected.xTarget,
      parsedAmount,
      holderDiscountPct,
    );
  }, [selected, tradeSide, parsedAmount, holderDiscountPct]);

  const sellQuote = useMemo(() => {
    if (selected.graduated || tradeSide !== "sell" || parsedAmount <= 0n) return null;
    return quoteCurveSell(
      selected.xCur,
      selected.yCur,
      selected.xRaised,
      parsedAmount,
      holderDiscountPct,
    );
  }, [selected, tradeSide, parsedAmount, holderDiscountPct]);

  const creationFeeDiscounted =
    (LAUNCH_CREATION_FEE_XLM * BigInt(100 - holderDiscountPct)) / 100n;

  const handleCurveTrade = async () => {
    if (selected.graduated) {
      setActiveSection("swap");
      return;
    }
    if (tradeSide === "buy" && buyQuote) {
      await runSimulatedTwoStepTx(
        `Curve Buy ${selected.symbol} (${formatStroops(buyQuote.userXlmPaid, 2)} XLM)`,
        undefined,
        () => {
          setMarkets((prev) =>
            prev.map((m) => {
              if (m.tokenId !== selected.tokenId) return m;
              const nextRaised = m.xRaised + buyQuote.dxAcceptedNet;
              const nextX = m.xCur + buyQuote.dxAcceptedNet;
              const nextY = buyQuote.yNew;
              const graduated = buyQuote.willGraduate || nextRaised >= m.xTarget;
              return {
                ...m,
                xCur: nextX,
                yCur: nextY,
                xRaised: nextRaised,
                tokensSold: m.tokensSold + buyQuote.tokensOut,
                buybackBufferXlm: m.buybackBufferXlm + buyQuote.buybackXlm,
                graduated,
                lpLockedPermanent: graduated ? true : m.lpLockedPermanent,
                priceXlm: Number(nextX) / Number(nextY),
              };
            }),
          );
        },
      );
    } else if (tradeSide === "sell" && sellQuote) {
      await runSimulatedTwoStepTx(
        `Curve Sell ${formatStroops(parsedAmount, 0)} ${selected.symbol}`,
        undefined,
        () => {
          setMarkets((prev) =>
            prev.map((m) => {
              if (m.tokenId !== selected.tokenId) return m;
              return {
                ...m,
                xCur: sellQuote.xNew,
                yCur: m.yCur + parsedAmount,
                xRaised: m.xRaised - sellQuote.dxGross,
                tokensSold: m.tokensSold > parsedAmount ? m.tokensSold - parsedAmount : 0n,
                buybackBufferXlm: m.buybackBufferXlm + sellQuote.buybackXlm,
              };
            }),
          );
        },
      );
    }
  };

  const handleStageFile = async (file: File) => {
    setStageError(null);
    if (file.size > MAX_TOKEN_ICON_BYTES) {
      setStageError(`Icon exceeds 2 MB cap (${(file.size / (1024 * 1024)).toFixed(2)} MB)`);
      return;
    }
    setStagingBusy(true);
    try {
      const form = new FormData();
      form.append("kind", "token");
      form.append("file", file);
      const res = await fetch("/api/media/stage", { method: "POST", body: form });
      if (res.ok) {
        const data = (await res.json()) as { sha256: string; sizeBytes: number };
        setStagedFile({ name: file.name, sizeBytes: data.sizeBytes, sha256: data.sha256 });
      } else {
        // Local Vite dev fallback (computes real WebCrypto SHA-256)
        const buf = await file.arrayBuffer();
        const digest = await crypto.subtle.digest("SHA-256", buf);
        const sha256 = Array.from(new Uint8Array(digest))
          .map((b) => b.toString(16).padStart(2, "0"))
          .join("");
        setStagedFile({ name: file.name, sizeBytes: file.size, sha256 });
      }
    } catch {
      const buf = await file.arrayBuffer();
      const digest = await crypto.subtle.digest("SHA-256", buf);
      const sha256 = Array.from(new Uint8Array(digest))
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("");
      setStagedFile({ name: file.name, sizeBytes: file.size, sha256 });
    } finally {
      setStagingBusy(false);
    }
  };

  const handleDeployLaunch = async () => {
    if (!newName.trim() || !newSymbol.trim()) return;
    const sym = newSymbol.trim().toUpperCase().slice(0, 8);
    const txHash = await runSimulatedTwoStepTx(
      `Launch ${sym} (${formatStroops(creationFeeDiscounted, 2)} XLM -> FeeRouter)`,
    );

    // Stage 2: Commit staged R2 SHA-256 to Arweave after confirmed on-chain 50 XLM tx
    let arweaveUri = `ar://saturn_${(stagedFile?.sha256 || txHash).slice(0, 36)}`;
    if (stagedFile) {
      try {
        const res = await fetch("/api/media/commit", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            sha256: stagedFile.sha256,
            txHash,
            kind: "token",
            expectedPayer: walletAddress,
          }),
        });
        if (res.ok) {
          const data = (await res.json()) as { arweaveUri?: string };
          if (data.arweaveUri) arweaveUri = data.arweaveUri;
        }
      } catch {
        // Keep deterministic ar:// fallback in pure Vite dev mode
      }
    }

    const newMarket: SaturnTokenMarket = {
      tokenId: `C${sym.padEnd(6, "X")}7${txHash.slice(0, 48).toUpperCase()}`,
      symbol: sym,
      name: newName.trim(),
      tagline: newTagline.trim() || "Fair-launch SEP-41 bonding curve on Saturn",
      creator: walletAddress || "GCREATOR",
      metadataUri: arweaveUri,
      isStrn: false,
      isImmutable: true,
      lpLockedPermanent: false,
      graduated: false,
      spotlightActive: false,
      totalSupply: STD_TOTAL_SUPPLY,
      xCur: STD_X0,
      yCur: STD_Y0,
      xRaised: 0n,
      xTarget: STD_X_TARGET,
      tCurve: STD_T_CURVE,
      tokensSold: 0n,
      buybackBufferXlm: 0n,
      reserveXlm: 0n,
      reserveTok: 0n,
      ammFeeBps: 50,
      twap30mXlm: 0.00001837,
      priceXlm: 0.00001837,
      change24hPct: 0,
      volume24hXlm: 0,
      blackHoleStroops: 0n,
      stakingPoolId: "",
      stakingAprPct: 0,
      unreleasedReserve: 0n,
      fastReserve: 0n,
      sparkline: [0.00001837, 0.00001837],
    };

    setMarkets((prev) => [prev[0], newMarket, ...prev.slice(1)]);
    setSelectedTokenId(newMarket.tokenId);
    setCreateOpen(false);
    setNewName("");
    setNewSymbol("");
    setNewTagline("");
    setStagedFile(null);
  };

  return (
    <div className="space-y-6">
      {/* Header Banner */}
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex items-center gap-2 text-xs font-medium text-[#00d4a8]">
            <Rocket className="h-3.5 w-3.5" />
            <span>Fair-Launch SEP-41 Bonding Curves • Zero Mint Authority</span>
          </div>
          <h1 className="font-display mt-1 text-2xl font-bold text-white">Saturn Launchpad</h1>
          <p className="mt-1 text-xs text-slate-400">
            Ceiling-safe virtual curves graduating at exact{" "}
            <span className="font-mono-tabular text-slate-200">30,000 XLM</span> net (
            <span className="font-mono-tabular text-[#00d4a8]">0.00%</span> price jump) with 100% LP
            locked in immutable <code className="text-slate-300">TokenLocker</code>.
          </p>
        </div>
        <button
          onClick={() => setCreateOpen(true)}
          className="saturn-cta flex items-center gap-2 rounded-xl px-4 py-2.5 text-xs"
        >
          <Plus className="h-4 w-4" />
          <span>Launch Token ({formatStroops(creationFeeDiscounted, 1)} XLM)</span>
        </button>
      </div>

      {/* Main Split: Launch Cards + Active Trade Panel */}
      <div className="grid grid-cols-1 gap-6 xl:grid-cols-12">
        {/* Launch List */}
        <div className="space-y-3 xl:col-span-7">
          {orderedMarkets.map((m) => {
            const pct = Math.min(
              100,
              Number((m.xRaised * 10_000n) / (m.xTarget || 1n)) / 100,
            );
            const isSel = m.tokenId === selected.tokenId;
            return (
              <div
                key={m.tokenId}
                onClick={() => setSelectedTokenId(m.tokenId)}
                className={`glass-card glass-card-hover cursor-pointer rounded-2xl p-4 ${
                  isSel ? "border-[#00d4a8]/55 ring-1 ring-[#00d4a8]/25" : ""
                } ${m.isStrn ? "bg-gradient-to-r from-[#00d4a8]/[0.07] via-[#0b0f17]/90 to-[#0b0f17]/90" : ""}`}
              >
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="flex items-start gap-3">
                    <div
                      className={`flex h-11 w-11 shrink-0 items-center justify-center rounded-xl font-display text-sm font-bold ${
                        m.isStrn
                          ? "bg-[#00d4a8] text-[#04110d]"
                          : "bg-white/[0.06] text-[#00d4a8] ring-1 ring-white/10"
                      }`}
                    >
                      {m.symbol.slice(0, 4)}
                    </div>
                    <div>
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-display text-sm font-bold text-white">{m.name}</span>
                        <span className="font-mono-tabular text-xs text-slate-400">${m.symbol}</span>
                        {m.isStrn && (
                          <span className="inline-flex items-center gap-1 rounded-md bg-[#00d4a8]/20 px-2 py-0.5 text-[10px] font-semibold text-[#00d4a8]">
                            <Pin className="h-2.5 w-2.5" /> PINNED #1 FLAGSHIP
                          </span>
                        )}
                        {m.graduated ? (
                          <span className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-2 py-0.5 text-[10px] font-medium text-emerald-300">
                            <Lock className="h-2.5 w-2.5" /> Graduated • LP Locked
                          </span>
                        ) : (
                          <span className="rounded-md bg-sky-500/15 px-2 py-0.5 text-[10px] font-medium text-sky-300">
                            Live Curve
                          </span>
                        )}
                        {m.isImmutable && (
                          <span className="inline-flex items-center gap-1 rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] text-slate-300">
                            <ShieldCheck className="h-2.5 w-2.5 text-[#00d4a8]" /> Immutable URI
                          </span>
                        )}
                      </div>
                      <p className="mt-1 text-xs text-slate-400">{m.tagline}</p>
                    </div>
                  </div>
                  <div className="text-right">
                    <div className="font-mono-tabular text-sm font-semibold text-white">
                      {m.priceXlm.toFixed(m.isStrn ? 5 : 7)} XLM
                    </div>
                    <div
                      className={`font-mono-tabular text-xs ${
                        m.change24hPct >= 0 ? "text-[#00d4a8]" : "text-rose-400"
                      }`}
                    >
                      {m.change24hPct >= 0 ? "+" : ""}
                      {m.change24hPct.toFixed(2)}%
                    </div>
                  </div>
                </div>

                {/* Bonding Curve Progress Bar */}
                <div className="mt-4">
                  <div className="flex items-center justify-between text-[11px]">
                    <span className="text-slate-400">
                      Net Raised:{" "}
                      <strong className="font-mono-tabular text-slate-200">
                        {formatStroops(m.xRaised, 0)} / {formatStroops(m.xTarget, 0)} XLM
                      </strong>
                    </span>
                    <span className="font-mono-tabular font-semibold text-[#00d4a8]">
                      {pct.toFixed(1)}%
                    </span>
                  </div>
                  <div className="mt-1.5 h-2 overflow-hidden rounded-full bg-white/[0.06]">
                    <div
                      className="h-full rounded-full bg-gradient-to-r from-[#00d4a8]/70 to-[#00d4a8] transition-all duration-300"
                      style={{ width: `${pct}%` }}
                    />
                  </div>
                  <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[10px] text-slate-500">
                    <span>
                      0.20% Post-Grad Buyback Buffer:{" "}
                      <strong className="font-mono-tabular text-slate-300">
                        {formatStroops(m.buybackBufferXlm, 2)} XLM
                      </strong>
                    </span>
                    <span className="flex items-center gap-1">
                      <Flame className="h-3 w-3 text-[#00d4a8]" />
                      BlackHole:{" "}
                      <strong className="font-mono-tabular text-slate-300">
                        {formatStroops(m.blackHoleStroops, 0)} {m.symbol}
                      </strong>
                    </span>
                  </div>
                </div>
              </div>
            );
          })}
        </div>

        {/* Interactive Curve Trade Box */}
        <div className="xl:col-span-5">
          <div className="glass-card sticky top-[92px] rounded-2xl p-5">
            <div className="flex items-center justify-between">
              <div>
                <div className="text-xs text-slate-400">Selected Launch</div>
                <div className="font-display text-lg font-bold text-white">
                  {selected.name} <span className="text-[#00d4a8]">${selected.symbol}</span>
                </div>
              </div>
              {selected.graduated ? (
                <button
                  onClick={() => setActiveSection("swap")}
                  className="saturn-cta rounded-xl px-3.5 py-2 text-xs"
                >
                  Trade on SaturnAMM
                </button>
              ) : (
                <div className="flex rounded-xl bg-white/[0.05] p-1 text-xs">
                  <button
                    onClick={() => setTradeSide("buy")}
                    className={`rounded-lg px-3 py-1 font-semibold transition ${
                      tradeSide === "buy" ? "bg-[#00d4a8] text-[#04110d]" : "text-slate-400"
                    }`}
                  >
                    Buy
                  </button>
                  <button
                    onClick={() => setTradeSide("sell")}
                    className={`rounded-lg px-3 py-1 font-semibold transition ${
                      tradeSide === "sell" ? "bg-rose-500 text-white" : "text-slate-400"
                    }`}
                  >
                    Sell
                  </button>
                </div>
              )}
            </div>

            {selected.graduated ? (
              <div className="mt-5 space-y-3 rounded-xl border border-[#00d4a8]/25 bg-[#00d4a8]/[0.05] p-4 text-xs text-slate-300">
                <div className="font-semibold text-[#00d4a8]">
                  Graduated to SaturnAMM — Exact P_end == P_amm Continuity
                </div>
                <p className="leading-relaxed text-slate-400">
                  100% of initial LP is permanently locked inside non-upgradable{" "}
                  <code className="text-slate-200">TokenLocker</code>, and the 30% staking endowment
                  is live in <code className="text-slate-200">StakingPool</code>.
                </p>
                <div className="grid grid-cols-2 gap-2 pt-1 font-mono-tabular text-[11px]">
                  <div className="rounded-lg bg-black/30 p-2.5">
                    <div className="text-slate-500">AMM XLM Reserve</div>
                    <div className="mt-0.5 text-white">{formatStroops(selected.reserveXlm, 0)} XLM</div>
                  </div>
                  <div className="rounded-lg bg-black/30 p-2.5">
                    <div className="text-slate-500">Dynamic AMM Fee</div>
                    <div className="mt-0.5 text-[#00d4a8]">{(selected.ammFeeBps / 100).toFixed(2)}%</div>
                  </div>
                </div>
                <button
                  onClick={() =>
                    runSimulatedTwoStepTx(`Flush Post-Grad TWAP Buyback (${selected.symbol})`)
                  }
                  className="w-full rounded-xl border border-[#00d4a8]/40 bg-[#00d4a8]/10 py-2.5 font-semibold text-[#00d4a8] transition hover:bg-[#00d4a8]/20"
                >
                  Trigger TWAP-Dripped Post-Grad Buyback ({formatStroops(selected.buybackBufferXlm, 1)} XLM)
                </button>
              </div>
            ) : (
              <div className="mt-5 space-y-4">
                <div>
                  <label className="flex items-center justify-between text-xs text-slate-400">
                    <span>{tradeSide === "buy" ? "Spend Budget (XLM)" : `Sell Amount (${selected.symbol})`}</span>
                    <span className="font-mono-tabular text-[11px] text-slate-500">
                      1.00% curve fee {holderDiscountPct > 0 ? `(-${holderDiscountPct}% on router share)` : ""}
                    </span>
                  </label>
                  <input
                    type="text"
                    value={amountInput}
                    onChange={(e) => setAmountInput(e.target.value)}
                    className="font-mono-tabular mt-1.5 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3.5 py-3 text-base font-semibold text-white focus:border-[#00d4a8] focus:outline-none"
                  />
                  {tradeSide === "buy" && (
                    <div className="mt-2 flex gap-2">
                      {["100", "500", "2500", "10000"].map((preset) => (
                        <button
                          key={preset}
                          onClick={() => setAmountInput(preset)}
                          className="font-mono-tabular flex-1 rounded-lg border border-white/[0.08] bg-white/[0.03] py-1 text-[11px] text-slate-300 hover:border-[#00d4a8]/40 hover:text-[#00d4a8]"
                        >
                          {preset} XLM
                        </button>
                      ))}
                    </div>
                  )}
                </div>

                {/* Exact BigInt SDK Quote Breakdown */}
                <div className="space-y-2 rounded-xl border border-white/[0.07] bg-[#06080d]/85 p-3.5 text-xs">
                  {tradeSide === "buy" && buyQuote ? (
                    <>
                      <div className="flex justify-between">
                        <span className="text-slate-400">Estimated Output</span>
                        <span className="font-mono-tabular font-bold text-[#00d4a8]">
                          {formatStroops(buyQuote.tokensOut, 2)} {selected.symbol}
                        </span>
                      </div>
                      <div className="flex justify-between text-[11px]">
                        <span className="text-slate-500">Creator Pull Vault (30 bps)</span>
                        <span className="font-mono-tabular text-slate-300">
                          {formatStroops(buyQuote.creatorXlm, 4)} XLM
                        </span>
                      </div>
                      <div className="flex justify-between text-[11px]">
                        <span className="text-slate-500">Post-Grad Buyback Queue (20 bps)</span>
                        <span className="font-mono-tabular text-slate-300">
                          {formatStroops(buyQuote.buybackXlm, 4)} XLM
                        </span>
                      </div>
                      <div className="flex justify-between text-[11px]">
                        <span className="text-slate-500">FeeRouter 80/20 Split (50 bps)</span>
                        <span className="font-mono-tabular text-slate-300">
                          {formatStroops(buyQuote.routerXlm, 4)} XLM
                        </span>
                      </div>
                      {buyQuote.willGraduate && (
                        <div className="mt-2 rounded-lg bg-[#00d4a8]/15 p-2 text-[11px] text-[#00d4a8]">
                          <strong>Atomic Graduation Triggered!</strong> Partial-fills exact target &
                          refunds{" "}
                          <span className="font-mono-tabular font-bold">
                            {formatStroops(buyQuote.xlmRefunded, 2)} XLM
                          </span>{" "}
                          excess automatically.
                        </div>
                      )}
                    </>
                  ) : tradeSide === "sell" && sellQuote ? (
                    <>
                      <div className="flex justify-between">
                        <span className="text-slate-400">Net XLM Received</span>
                        <span className="font-mono-tabular font-bold text-white">
                          {formatStroops(sellQuote.userXlmOut, 4)} XLM
                        </span>
                      </div>
                      <div className="flex justify-between text-[11px]">
                        <span className="text-slate-500">Creator (30 bps) + Buyback (20 bps)</span>
                        <span className="font-mono-tabular text-slate-300">
                          {formatStroops(sellQuote.creatorXlm + sellQuote.buybackXlm, 4)} XLM
                        </span>
                      </div>
                    </>
                  ) : (
                    <div className="text-center text-slate-500">Enter a valid amount to quote</div>
                  )}
                </div>

                <button
                  onClick={handleCurveTrade}
                  disabled={tradeSide === "buy" ? !buyQuote : !sellQuote}
                  className="saturn-cta w-full rounded-xl py-3 text-xs"
                >
                  {tradeSide === "buy"
                    ? buyQuote?.willGraduate
                      ? `Buy & Graduate ${selected.symbol} to SaturnAMM`
                      : `Buy ${selected.symbol} on Bonding Curve`
                    : `Sell ${selected.symbol} for XLM`}
                </button>
              </div>
            )}
          </div>
        </div>
      </div>

      {/* Create Launch Modal (Two-Stage R2 -> Confirmed 50 XLM TX -> Arweave Pipeline) */}
      {createOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
          <div className="glass-card w-full max-w-lg rounded-2xl p-6 shadow-2xl">
            <div className="flex items-center justify-between">
              <div>
                <h2 className="font-display text-lg font-bold text-white">Launch Fair SEP-41 Token</h2>
                <p className="text-xs text-slate-400">
                  Two-Stage Pipeline: Cloudflare R2 (24h TTL) -&gt; 50 XLM Soroban TX -&gt; Permanent{" "}
                  <code className="text-[#00d4a8]">ar://</code> Pin
                </p>
              </div>
              <button
                onClick={() => setCreateOpen(false)}
                className="rounded-lg p-1.5 text-slate-400 hover:bg-white/10 hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="mt-4 space-y-3.5">
              <div className="grid grid-cols-2 gap-3">
                <div>
                  <label className="text-xs text-slate-400">Token Name</label>
                  <input
                    value={newName}
                    onChange={(e) => setNewName(e.target.value)}
                    placeholder="e.g. Andromeda"
                    className="mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white focus:border-[#00d4a8] focus:outline-none"
                  />
                </div>
                <div>
                  <label className="text-xs text-slate-400">Ticker Symbol</label>
                  <input
                    value={newSymbol}
                    onChange={(e) => setNewSymbol(e.target.value.toUpperCase())}
                    placeholder="ANDR"
                    maxLength={8}
                    className="font-mono-tabular mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white focus:border-[#00d4a8] focus:outline-none"
                  />
                </div>
              </div>

              <div>
                <label className="text-xs text-slate-400">Description</label>
                <input
                  value={newTagline}
                  onChange={(e) => setNewTagline(e.target.value)}
                  placeholder="Short description stored inside Arweave metadata JSON"
                  className="mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white focus:border-[#00d4a8] focus:outline-none"
                />
              </div>

              {/* Stage 1: R2 Staging Upload */}
              <div>
                <label className="text-xs text-slate-400">
                  Token Icon (Stage 1: R2 SHA-256 staging, max 2 MB)
                </label>
                <label className="mt-1 flex cursor-pointer items-center justify-between rounded-xl border border-dashed border-white/15 bg-[#06080d]/80 px-4 py-3 text-xs transition hover:border-[#00d4a8]/50">
                  <span className="flex items-center gap-2 text-slate-300">
                    <Upload className="h-4 w-4 text-[#00d4a8]" />
                    {stagingBusy
                      ? "Computing SHA-256 & staging to R2..."
                      : stagedFile
                        ? `${stagedFile.name} (${(stagedFile.sizeBytes / 1024).toFixed(1)} KB)`
                        : "Select PNG / SVG / WebP icon (<= 2 MB)"}
                  </span>
                  <input
                    type="file"
                    accept="image/*"
                    className="hidden"
                    onChange={(e) => {
                      const f = e.target.files?.[0];
                      if (f) handleStageFile(f);
                    }}
                  />
                </label>
                {stagedFile && (
                  <div className="font-mono-tabular mt-1.5 text-[10px] text-[#00d4a8]">
                    Staged R2 SHA-256: {stagedFile.sha256.slice(0, 24)}... (24h auto-expire if unpaid)
                  </div>
                )}
                {stageError && <div className="mt-1 text-[11px] text-rose-400">{stageError}</div>}
              </div>

              {/* Locked Tokenomics Summary */}
              <div className="rounded-xl border border-white/[0.08] bg-white/[0.02] p-3 text-[11px] text-slate-400">
                <div className="flex items-center gap-1.5 font-semibold text-slate-200">
                  <Sparkles className="h-3.5 w-3.5 text-[#00d4a8]" />
                  <span>Locked Standard 1,000,000,000 Supply Split (Zero Mint Authority)</span>
                </div>
                <div className="mt-2 grid grid-cols-2 gap-1.5 font-mono-tabular text-[10px]">
                  <span>50% Bonding Curve (500M)</span>
                  <span>30% StakingPool Seed (300M)</span>
                  <span>15% SaturnAMM Pool (150M)</span>
                  <span>5% Creator Vesting (2.5M/wk × 20)</span>
                </div>
              </div>

              <button
                onClick={handleDeployLaunch}
                disabled={!newName.trim() || !newSymbol.trim() || stagingBusy}
                className="saturn-cta w-full rounded-xl py-3 text-xs"
              >
                Pay {formatStroops(creationFeeDiscounted, 2)} XLM &amp; Pin Permanently to Arweave
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
