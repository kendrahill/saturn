import { CheckCircle2, Coins, Gift, ShieldCheck, Wallet } from "lucide-react";
import { formatStroops } from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";

export function PortfolioPage() {
  const {
    walletAddress,
    primaryXlmDomain,
    holderDiscountPct,
    creatorClaims,
    setCreatorClaims,
    runSimulatedTwoStepTx,
  } = useSaturn();

  const totalClaimableXlm =
    creatorClaims.curveFeesXlm +
    creatorClaims.graduationBonusesXlm +
    creatorClaims.ammFeesXlm +
    creatorClaims.nftRoyaltiesXlm +
    creatorClaims.bidEscrowRefundsXlm;

  const handleClaimAllXlm = async () => {
    if (totalClaimableXlm <= 0n) return;
    await runSimulatedTwoStepTx(
      `Claim ${formatStroops(totalClaimableXlm, 2)} XLM from Creator Pull Vaults`,
      undefined,
      () => {
        setCreatorClaims((prev) => ({
          ...prev,
          curveFeesXlm: 0n,
          graduationBonusesXlm: 0n,
          ammFeesXlm: 0n,
          nftRoyaltiesXlm: 0n,
          bidEscrowRefundsXlm: 0n,
        }));
      },
    );
  };

  const handleClaimVesting = async (tokenId: string, symbol: string, amt: bigint) => {
    await runSimulatedTwoStepTx(
      `Claim ${formatStroops(amt, 0)} ${symbol} (20-Week Creator Vesting)`,
      undefined,
      () => {
        setCreatorClaims((prev) => ({
          ...prev,
          vestingTokens: prev.vestingTokens.map((v) =>
            v.tokenId === tokenId ? { ...v, claimableStroops: 0n } : v,
          ),
        }));
      },
    );
  };

  return (
    <div className="space-y-6">
      {/* Resolved .xlm Identity Header */}
      <div className="glass-card flex flex-wrap items-center justify-between gap-4 rounded-2xl p-6">
        <div className="flex items-center gap-4">
          <div className="flex h-14 w-14 items-center justify-center rounded-2xl bg-gradient-to-br from-[#00d4a8]/25 to-[#00d4a8]/5 text-[#00d4a8] ring-1 ring-[#00d4a8]/40">
            <Wallet className="h-6 w-6" />
          </div>
          <div>
            <div className="flex items-center gap-2">
              <h1 className="font-display text-xl font-bold text-white">
                {primaryXlmDomain ?? "Unresolved Stellar Account"}
              </h1>
              {primaryXlmDomain && (
                <span className="inline-flex items-center gap-1 rounded-md bg-[#00d4a8]/15 px-2 py-0.5 text-[10px] font-semibold text-[#00d4a8]">
                  <CheckCircle2 className="h-3 w-3" /> Bidirectional Reverse Verified (+5% off)
                </span>
              )}
            </div>
            <div className="font-mono-tabular mt-1 text-xs text-slate-400">
              {walletAddress ?? "Connect your Stellar wallet to read live on-chain balances & pull vaults"}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-2 rounded-xl border border-[#00d4a8]/30 bg-[#00d4a8]/10 px-4 py-2 text-xs font-semibold text-[#00d4a8]">
          <ShieldCheck className="h-4 w-4" />
          <span>Active Fee Discount: -{holderDiscountPct}%</span>
        </div>
      </div>

      {/* Pull-Based Creator XLM Claim Center */}
      <div className="grid grid-cols-1 gap-6 lg:grid-cols-12">
        <div className="glass-card space-y-4 rounded-2xl p-6 lg:col-span-7">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div>
              <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
                <Coins className="h-4 w-4 text-[#00d4a8]" />
                <span>Pull-Based Creator XLM Claim Center</span>
              </h2>
              <p className="mt-0.5 text-xs text-slate-400">
                100% pull-claimable <code className="text-slate-300">claimable_xlm[creator]</code> —
                zero push transfers, zero deleted-account DoS.
              </p>
            </div>
            <button
              onClick={handleClaimAllXlm}
              disabled={totalClaimableXlm <= 0n}
              className="saturn-cta rounded-xl px-4 py-2.5 text-xs"
            >
              Claim {formatStroops(totalClaimableXlm, 2)} XLM
            </button>
          </div>

          <div className="divide-y divide-white/[0.06] rounded-xl border border-white/[0.07] bg-[#06080d]/85 text-xs">
            {[
              { label: "Launchpad Bonding Curve Fees (30 bps)", amount: creatorClaims.curveFeesXlm },
              { label: "Graduation Bonuses (200 XLM / Launch)", amount: creatorClaims.graduationBonusesXlm },
              { label: "SaturnAMM Swap Fees (12.5% XLM Leg)", amount: creatorClaims.ammFeesXlm },
              { label: "SEP-50 NFT Secondary Royalties (0–10%)", amount: creatorClaims.nftRoyaltiesXlm },
              { label: "BidEscrow Refund Fallbacks (try_transfer)", amount: creatorClaims.bidEscrowRefundsXlm },
            ].map((row) => (
              <div key={row.label} className="flex items-center justify-between px-4 py-3">
                <span className="text-slate-300">{row.label}</span>
                <span className="font-mono-tabular font-semibold text-white">
                  {formatStroops(row.amount, 4)} XLM
                </span>
              </div>
            ))}
          </div>
        </div>

        {/* 20-Week Creator Vesting + Airdrop Inbox */}
        <div className="space-y-4 lg:col-span-5">
          <div className="glass-card space-y-3 rounded-2xl p-6">
            <h2 className="font-display text-base font-bold text-white">
              20-Week Creator Vesting (5% / wk)
            </h2>
            {creatorClaims.vestingTokens.map((v) => (
              <div
                key={v.tokenId}
                className="flex items-center justify-between rounded-xl border border-white/[0.08] bg-[#06080d]/85 p-3.5 text-xs"
              >
                <div>
                  <div className="font-semibold text-white">${v.symbol} Vesting</div>
                  <div className="text-[11px] text-slate-400">
                    Week {v.weeksUnlocked} / {v.totalWeeks} unlocked
                  </div>
                </div>
                <button
                  onClick={() => handleClaimVesting(v.tokenId, v.symbol, v.claimableStroops)}
                  disabled={v.claimableStroops <= 0n}
                  className="rounded-lg bg-[#00d4a8]/15 px-3 py-1.5 font-mono-tabular text-[11px] font-semibold text-[#00d4a8] hover:bg-[#00d4a8]/25 disabled:opacity-40"
                >
                  {v.claimableStroops > 0n
                    ? `Claim ${formatStroops(v.claimableStroops, 0)}`
                    : "Claimed"}
                </button>
              </div>
            ))}
          </div>

          <div className="glass-card space-y-2 rounded-2xl p-6">
            <h2 className="font-display flex items-center gap-2 text-base font-bold text-white">
              <Gift className="h-4 w-4 text-[#00d4a8]" />
              <span>AirdropHub Merkle Inbox</span>
            </h2>
            <p className="text-xs text-slate-400">
              Verified on-chain Merkle-root drops (<code className="text-slate-300">claims &lt;= paid_recipient_cap</code>) will appear automatically once Phase 3 <code className="text-slate-300">AirdropHub</code> is deployed.
            </p>
          </div>
        </div>
      </div>
    </div>
  );
}
