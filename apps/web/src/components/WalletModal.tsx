import { X, Wallet, Sparkles, Shield } from "lucide-react";
import { useSaturn, type WalletProviderId } from "../context/SaturnContext";

const PROVIDERS: Array<{ id: WalletProviderId; name: string; desc: string; tag: string }> = [
  { id: "freighter", name: "Freighter", desc: "Official Stellar Soroban browser extension", tag: "Recommended" },
  { id: "lobstr", name: "LOBSTR Vault", desc: "Mobile & multi-sig Stellar wallet via WalletConnect", tag: "Mobile" },
  { id: "xbull", name: "xBull Wallet", desc: "Full Classic + Soroban power-user wallet", tag: "Extension" },
  { id: "testnet-preview", name: "Testnet Preview Wallet", desc: "Instant sandbox G... account to test 2-tx RestoreFootprint UX", tag: "Sandbox" },
];

export function WalletModal() {
  const { walletModalOpen, setWalletModalOpen, connectWallet, governanceAdmin } = useSaturn();
  if (!walletModalOpen) return null;

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
      <div className="glass-card w-full max-w-md rounded-2xl p-6 shadow-2xl">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="font-display text-lg font-bold text-white">Connect Stellar Wallet</h2>
            <p className="mt-0.5 text-xs text-slate-400">
              Supports Soroban 2-tx RestoreFootprintOp & atomic Classic operations
            </p>
          </div>
          <button
            onClick={() => setWalletModalOpen(false)}
            className="rounded-lg p-1.5 text-slate-400 hover:bg-white/10 hover:text-white"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-5 space-y-2.5">
          {PROVIDERS.map((p) => (
            <button
              key={p.id}
              onClick={() => connectWallet(p.id)}
              className="flex w-full items-center justify-between rounded-xl border border-white/[0.08] bg-[#0b0f17]/90 p-3.5 text-left transition hover:border-[#00d4a8]/45 hover:bg-[#00d4a8]/[0.05]"
            >
              <div className="flex items-center gap-3">
                <div className="flex h-9 w-9 items-center justify-center rounded-xl bg-white/[0.06] text-[#00d4a8]">
                  {p.id === "testnet-preview" ? <Sparkles className="h-4 w-4" /> : <Wallet className="h-4 w-4" />}
                </div>
                <div>
                  <div className="text-sm font-semibold text-white">{p.name}</div>
                  <div className="text-[11px] text-slate-400">{p.desc}</div>
                </div>
              </div>
              <span className="rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] font-medium text-slate-300">
                {p.tag}
              </span>
            </button>
          ))}
        </div>

        {/* Dev/Testnet Foundation Admin Sign-In Test Switch (only connects the Governance admin key in preview) */}
        <div className="mt-4 border-t border-white/[0.08] pt-3.5">
          <button
            onClick={() => connectWallet("testnet-preview", governanceAdmin)}
            className="flex w-full items-center justify-between rounded-xl border border-dashed border-amber-400/25 bg-amber-400/[0.04] px-3.5 py-2.5 text-left text-[11px] text-amber-200/80 transition hover:border-amber-400/50"
          >
            <span className="flex items-center gap-2">
              <Shield className="h-3.5 w-3.5 text-amber-400" />
              <span>Preview as On-Chain Governance Admin (Tests Lazy Admin Chunk)</span>
            </span>
          </button>
        </div>
      </div>
    </div>
  );
}
