import { useState } from "react";
import { ArrowRightLeft, Coins, Gift, Lock, Merge, Trash2, Wrench } from "lucide-react";
import { useSaturn } from "../context/SaturnContext";

export function ToolsPage() {
  const { runSimulatedTwoStepTx, holderDiscountPct } = useSaturn();
  const [sacCode, setSacCode] = useState("USDC");
  const [sacIssuer, setSacIssuer] = useState("GA5ZSEJYB37JRC5AVCIA5MOP4RHTM335X2KGX3IHOJAPP5RE34K4KZVN");
  const [mergeDest, setMergeDest] = useState("");
  const [reclaimCount] = useState(14);
  const [customTokName, setCustomTokName] = useState("");
  const [customTokSym, setCustomTokSym] = useState("");
  const [airdropCap, setAirdropCap] = useState(500);

  const reclaimFeeXlm = ((reclaimCount * 0.05) * (100 - holderDiscountPct)) / 100;
  const customTokFee = (75 * (100 - holderDiscountPct)) / 100;
  const merkleBaseFee = Math.min(100, Math.max(20, airdropCap * 0.05));
  const merkleNetFee = (merkleBaseFee * (100 - holderDiscountPct)) / 100;

  return (
    <div className="space-y-6">
      <div>
        <div className="flex items-center gap-2 text-xs font-medium text-[#00d4a8]">
          <Wrench className="h-3.5 w-3.5" />
          <span>Atomic Classic + Soroban Native Utilities • Zero Custodial Bridges</span>
        </div>
        <h1 className="font-display mt-1 text-2xl font-bold text-white">Stellar Utility Suite</h1>
      </div>

      <div className="grid grid-cols-1 gap-5 lg:grid-cols-2">
        {/* Atomic Classic Trustline Reclaimer */}
        <div className="glass-card space-y-3 rounded-2xl p-5">
          <div className="flex items-center justify-between">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Trash2 className="h-4 w-4 text-[#00d4a8]" />
              <span>Classic Trustline Reclaimer</span>
            </h2>
            <span className="rounded-md bg-white/[0.06] px-2 py-0.5 font-mono-tabular text-[10px] text-slate-300">
              &lt;= 90 Ops / Atomic Tx
            </span>
          </div>
          <p className="text-xs text-slate-400">
            Reclaims 0.50 XLM base reserve per zero-balance trustline (skipping open DEX offers/LP
            shares). Routes 80% fee directly to <code className="text-slate-200">G_FOUNDATION</code>{" "}
            and 20% to <code className="text-slate-200">G_COLLECTOR</code> inside ONE atomic Classic tx.
          </p>
          <div className="rounded-xl bg-[#06080d]/85 p-3 font-mono-tabular text-xs">
            <div className="flex justify-between text-slate-400">
              <span>Eligible zero-balance trustlines</span>
              <span className="text-white">{reclaimCount} trustlines</span>
            </div>
            <div className="mt-1 flex justify-between text-slate-400">
              <span>Reclaimable XLM Reserve</span>
              <span className="text-[#00d4a8]">+{(reclaimCount * 0.5).toFixed(2)} XLM</span>
            </div>
            <div className="mt-1 flex justify-between text-slate-400">
              <span>Atomic 80/20 Fee (10% minus -{holderDiscountPct}%)</span>
              <span className="text-slate-200">{reclaimFeeXlm.toFixed(4)} XLM</span>
            </div>
          </div>
          <button
            onClick={() =>
              runSimulatedTwoStepTx(`Reclaim ${reclaimCount} Classic Trustlines (Atomic 80/20)`)
            }
            className="saturn-cta w-full rounded-xl py-2.5 text-xs"
          >
            Reclaim {(reclaimCount * 0.5 - reclaimFeeXlm).toFixed(2)} Net XLM
          </button>
        </div>

        {/* Classic Account Merger */}
        <div className="glass-card space-y-3 rounded-2xl p-5">
          <div className="flex items-center justify-between">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Merge className="h-4 w-4 text-[#00d4a8]" />
              <span>Classic Account Merger</span>
            </h2>
            <span className="rounded-md bg-white/[0.06] px-2 py-0.5 font-mono-tabular text-[10px] text-slate-300">
              subentryCount == 0
            </span>
          </div>
          <p className="text-xs text-slate-400">
            Pre-verifies zero subentries and bundles atomic 80/20 fee payments (2.0 XLM flat, capped at
            10% when balance &lt; 2.5 XLM) strictly before <code className="text-slate-200">AccountMergeOp</code>.
          </p>
          <input
            value={mergeDest}
            onChange={(e) => setMergeDest(e.target.value)}
            placeholder="Surviving Destination G... Address"
            className="font-mono-tabular w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2.5 text-xs text-white focus:border-[#00d4a8] focus:outline-none"
          />
          <button
            disabled={!mergeDest.startsWith("G")}
            onClick={() => runSimulatedTwoStepTx("Atomic AccountMergeOp -> Destination")}
            className="saturn-cta w-full rounded-xl py-2.5 text-xs"
          >
            Verify subentryCount == 0 &amp; Merge Account
          </button>
        </div>

        {/* Classic-to-SEP-41 Native SAC Deployer */}
        <div className="glass-card space-y-3 rounded-2xl p-5">
          <div className="flex items-center justify-between">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <ArrowRightLeft className="h-4 w-4 text-[#00d4a8]" />
              <span>Native SAC Deployer (FromAsset)</span>
            </h2>
            <span className="rounded-md bg-[#00d4a8]/15 px-2 py-0.5 text-[10px] font-semibold text-[#00d4a8]">
              0 XLM (Free)
            </span>
          </div>
          <p className="text-xs text-slate-400">
            Invokes native Soroban <code className="text-slate-200">createStellarAssetContract</code>{" "}
            for 1:1 SEP-41 compatibility on any Classic asset with zero bridge custody risk.
          </p>
          <div className="grid grid-cols-3 gap-2">
            <input
              value={sacCode}
              onChange={(e) => setSacCode(e.target.value.toUpperCase())}
              placeholder="Code"
              className="font-mono-tabular rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white"
            />
            <input
              value={sacIssuer}
              onChange={(e) => setSacIssuer(e.target.value)}
              placeholder="Issuer G..."
              className="font-mono-tabular col-span-2 rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white"
            />
          </div>
          <button
            onClick={() => runSimulatedTwoStepTx(`Deploy Native SAC for ${sacCode}`)}
            className="w-full rounded-xl border border-[#00d4a8]/40 bg-[#00d4a8]/10 py-2.5 text-xs font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/20"
          >
            Deploy Native SEP-41 SAC (0 XLM Fee)
          </button>
        </div>

        {/* Immutable TokenLocker */}
        <div className="glass-card space-y-3 rounded-2xl p-5">
          <div className="flex items-center justify-between">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Lock className="h-4 w-4 text-[#00d4a8]" />
              <span>Immutable Token &amp; LP Locker</span>
            </h2>
            <span className="rounded-md bg-white/[0.06] px-2 py-0.5 font-mono-tabular text-[10px] text-slate-300">
              Non-Upgradable Vault
            </span>
          </div>
          <p className="text-xs text-slate-400">
            Deploy cryptographically permanent LP locks or cliff + linear SEP-41 vesting locks inside
            non-upgradable <code className="text-slate-200">TokenLocker</code> (25 XLM minus holder
            discount -&gt; FeeRouter).
          </p>
          <button
            onClick={() => runSimulatedTwoStepTx("TokenLocker.create_lock() (25 XLM)")}
            className="w-full rounded-xl border border-white/15 bg-white/[0.05] py-2.5 text-xs font-semibold text-white hover:border-[#00d4a8]/40 hover:text-[#00d4a8]"
          >
            Create Immutable SEP-41 / LP Lock
          </button>
        </div>

        {/* Custom Fixed-Supply SEP-41 Token Creator (75 XLM) */}
        <div className="glass-card space-y-3 rounded-2xl p-5">
          <div className="flex items-center justify-between">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Coins className="h-4 w-4 text-[#00d4a8]" />
              <span>Custom SEP-41 Token Creator</span>
            </h2>
            <span className="rounded-md bg-white/[0.06] px-2 py-0.5 font-mono-tabular text-[10px] text-[#00d4a8]">
              {customTokFee.toFixed(2)} XLM
            </span>
          </div>
          <p className="text-xs text-slate-400">
            Deploy a custom fixed-supply `decimals = 7` SEP-41 token with zero post-genesis mint
            authority and optional <code className="text-slate-200">ar://</code> immutability lock.
          </p>
          <div className="grid grid-cols-2 gap-2">
            <input
              value={customTokName}
              onChange={(e) => setCustomTokName(e.target.value)}
              placeholder="Token Name"
              className="rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white"
            />
            <input
              value={customTokSym}
              onChange={(e) => setCustomTokSym(e.target.value.toUpperCase())}
              placeholder="SYMBOL"
              className="font-mono-tabular rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white"
            />
          </div>
          <button
            disabled={!customTokName.trim() || !customTokSym.trim()}
            onClick={() =>
              runSimulatedTwoStepTx(
                `Deploy Custom SEP-41 ${customTokSym} (${customTokFee.toFixed(2)} XLM -> FeeRouter)`,
              )
            }
            className="saturn-cta w-full rounded-xl py-2.5 text-xs"
          >
            Deploy Custom SEP-41 ({customTokFee.toFixed(2)} XLM)
          </button>
        </div>

        {/* AirdropHub (Chunked 25-Recipient Multisend & Merkle Inbox) */}
        <div className="glass-card space-y-3 rounded-2xl p-5">
          <div className="flex items-center justify-between">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Gift className="h-4 w-4 text-[#00d4a8]" />
              <span>AirdropHub &amp; Merkle Inbox</span>
            </h2>
            <span className="rounded-md bg-white/[0.06] px-2 py-0.5 font-mono-tabular text-[10px] text-slate-300">
              {airdropCap >= 2000 ? "Unlimited Cap (100 XLM)" : `Cap: ${airdropCap}`}
            </span>
          </div>
          <p className="text-xs text-slate-400">
            Chunked &lt;= 25-recipient multisend or Merkle-root Inbox enforcing{" "}
            <code className="text-slate-200">claims &lt;= paid_recipient_cap</code> &amp; optional 90d+ clawback.
          </p>
          <div>
            <label className="flex justify-between text-[11px] text-slate-400">
              <span>Recipient Cap: {airdropCap >= 2000 ? "Unlimited (2,000+)" : airdropCap}</span>
              <span className="font-mono-tabular text-[#00d4a8]">{merkleNetFee.toFixed(2)} XLM</span>
            </label>
            <input
              type="range"
              min={50}
              max={2500}
              step={50}
              value={airdropCap}
              onChange={(e) => setAirdropCap(Number(e.target.value))}
              className="mt-1.5 w-full accent-[#00d4a8]"
            />
          </div>
          <button
            onClick={() =>
              runSimulatedTwoStepTx(
                `AirdropHub.create_merkle_campaign() (${merkleNetFee.toFixed(2)} XLM)`,
              )
            }
            className="w-full rounded-xl border border-[#00d4a8]/40 bg-[#00d4a8]/10 py-2.5 text-xs font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/20"
          >
            Create Merkle Airdrop Inbox Campaign
          </button>
        </div>
      </div>
    </div>
  );
}
