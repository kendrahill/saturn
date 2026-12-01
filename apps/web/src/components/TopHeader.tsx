import { Flame, Search, ShieldCheck, Wallet, LogOut } from "lucide-react";
import { formatStroops, STRN_TOTAL_SUPPLY } from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";

export function TopHeader() {
  const {
    network,
    setNetwork,
    rpcHealthy,
    latestLedger,
    markets,
    searchQuery,
    setSearchQuery,
    walletAddress,
    primaryXlmDomain,
    holderDiscountPct,
    xlmBalance,
    xlmUsdPrice,
    setWalletModalOpen,
    disconnectWallet,
    setActiveSection,
  } = useSaturn();

  const strn = markets.find((m) => m.isStrn) ?? markets[0];
  const strnUsd = strn.priceXlm * xlmUsdPrice;
  const strnMcapUsd = strnUsd * 21_000_000;
  const bhPct = Number((strn.blackHoleStroops * 10_000n) / STRN_TOTAL_SUPPLY) / 100;

  return (
    <header className="sticky top-0 z-30 flex h-[70px] w-full items-center justify-between gap-4 border-b border-white/[0.08] bg-[#06080d]/85 px-4 backdrop-blur-xl lg:px-6">
      {/* Live STRN Ticker + RPC Health */}
      <div className="flex items-center gap-4 overflow-x-auto">
        <button
          onClick={() => setActiveSection("explorer")}
          className="flex items-center gap-3 rounded-xl border border-white/[0.08] bg-[#0b0f17]/90 px-3 py-1.5 text-left transition hover:border-[#00d4a8]/40"
        >
          <div className="flex items-center gap-1.5">
            <span className="inline-block h-2 w-2 rounded-full bg-[#00d4a8] shadow-[0_0_8px_#00d4a8]" />
            <span className="font-display text-xs font-bold tracking-wide text-white">STRN</span>
          </div>
          <div className="font-mono-tabular flex items-center gap-2 text-xs">
            <span className="text-slate-100">${strnUsd.toFixed(4)}</span>
            <span className="text-[#00d4a8]">+{strn.change24hPct.toFixed(2)}%</span>
          </div>
          <div className="hidden items-center gap-2 border-l border-white/10 pl-2.5 text-[11px] text-slate-400 xl:flex">
            <span>
              MCap <strong className="font-mono-tabular text-slate-200">${(strnMcapUsd / 1000).toFixed(1)}k</strong>
            </span>
            <span className="flex items-center gap-1 text-[#00d4a8]">
              <Flame className="h-3 w-3" />
              <strong className="font-mono-tabular">{bhPct.toFixed(2)}%</strong> Black-Holed
            </span>
          </div>
        </button>

        {/* Network / RPC Health Indicator */}
        <button
          onClick={() => setNetwork(network === "testnet" ? "mainnet" : "testnet")}
          title={`Soroban RPC ${rpcHealthy ? "healthy" : "degraded"} • Ledger #${latestLedger.toLocaleString()}`}
          className="hidden items-center gap-2 rounded-lg border border-white/[0.08] bg-[#0b0f17]/80 px-2.5 py-1.5 text-xs text-slate-300 transition hover:border-white/20 sm:flex"
        >
          <span
            className={`h-2 w-2 rounded-full ${
              rpcHealthy ? "bg-[#00d4a8] shadow-[0_0_6px_#00d4a8]" : "bg-amber-400"
            }`}
          />
          <span className="capitalize">{network}</span>
          <span className="font-mono-tabular hidden text-[10px] text-slate-500 2xl:inline">
            #{latestLedger.toLocaleString()}
          </span>
        </button>
      </div>

      {/* Global Search */}
      <div className="relative hidden max-w-md flex-1 md:block">
        <Search className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2 text-slate-500" />
        <input
          type="text"
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          placeholder="Search STRN, tokens, SEP-50 NFTs, .xlm domains, G... addresses"
          className="w-full rounded-xl border border-white/[0.08] bg-[#0b0f17]/90 py-2 pr-3 pl-9 text-xs text-slate-100 placeholder:text-slate-500 focus:border-[#00d4a8]/60 focus:outline-none"
        />
      </div>

      {/* Wallet Connection */}
      <div className="flex items-center gap-2.5">
        {walletAddress ? (
          <>
            {holderDiscountPct > 0 && (
              <div className="hidden items-center gap-1 rounded-lg border border-[#00d4a8]/30 bg-[#00d4a8]/10 px-2.5 py-1 text-[11px] font-medium text-[#00d4a8] lg:flex">
                <ShieldCheck className="h-3.5 w-3.5" />
                <span className="tabular-nums">-{holderDiscountPct}% Fee Tier</span>
              </div>
            )}
            <button
              onClick={() => setActiveSection("portfolio")}
              className="flex items-center gap-2.5 rounded-xl border border-white/[0.1] bg-[#0b0f17] px-3 py-1.5 text-xs transition hover:border-[#00d4a8]/40"
            >
              <div className="text-right">
                <div className="font-medium text-white">
                  {primaryXlmDomain ?? `${walletAddress.slice(0, 5)}...${walletAddress.slice(-4)}`}
                </div>
                <div className="font-mono-tabular text-[10px] text-slate-400">
                  {formatStroops(xlmBalance, 2)} XLM
                </div>
              </div>
              <div className="flex h-7 w-7 items-center justify-center rounded-lg bg-[#00d4a8]/15 text-[#00d4a8]">
                <Wallet className="h-3.5 w-3.5" />
              </div>
            </button>
            <button
              onClick={disconnectWallet}
              title="Disconnect Wallet"
              className="rounded-xl border border-white/[0.08] bg-[#0b0f17] p-2 text-slate-400 transition hover:border-rose-500/40 hover:text-rose-400"
            >
              <LogOut className="h-4 w-4" />
            </button>
          </>
        ) : (
          <button
            onClick={() => setWalletModalOpen(true)}
            className="saturn-cta flex items-center gap-2 rounded-xl px-4 py-2 text-xs"
          >
            <Wallet className="h-4 w-4" />
            <span>Connect Wallet</span>
          </button>
        )}
      </div>
    </header>
  );
}
