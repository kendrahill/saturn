import { CheckCircle2, Loader2, RefreshCw, X } from "lucide-react";
import { useSaturn } from "../context/SaturnContext";

export function TxStatusToast() {
  const { txBanner, clearTxBanner } = useSaturn();
  if (!txBanner) return null;

  const isRestoring =
    txBanner.phase === "restoring_sign" || txBanner.phase === "restoring_submit";
  const isConfirmed = txBanner.phase === "confirmed";

  return (
    <div className="fixed right-5 bottom-5 z-50 w-full max-w-sm">
      <div
        className={`glass-card rounded-2xl p-4 shadow-2xl ${
          isConfirmed
            ? "border-[#00d4a8]/45"
            : isRestoring
              ? "border-amber-400/45"
              : "border-white/15"
        }`}
      >
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-start gap-3">
            <div className="mt-0.5">
              {isConfirmed ? (
                <CheckCircle2 className="h-5 w-5 text-[#00d4a8]" />
              ) : isRestoring ? (
                <RefreshCw className="h-5 w-5 animate-spin text-amber-400" />
              ) : (
                <Loader2 className="h-5 w-5 animate-spin text-[#00d4a8]" />
              )}
            </div>
            <div>
              <div className="text-xs font-semibold text-white">{txBanner.label}</div>
              <div className="mt-0.5 text-[11px] text-slate-400">{txBanner.detail}</div>
              {txBanner.restoredFootprint && (
                <div className="mt-1.5 inline-flex items-center gap-1 rounded-md bg-amber-400/10 px-2 py-0.5 text-[10px] font-medium text-amber-300">
                  2-Tx RestoreFootprintOp -&gt; InvokeHostFunctionOp
                </div>
              )}
              {txBanner.txHash && (
                <div className="font-mono-tabular mt-1.5 text-[10px] text-[#00d4a8]">
                  TX: {txBanner.txHash.slice(0, 14)}...{txBanner.txHash.slice(-8)}
                </div>
              )}
            </div>
          </div>
          <button
            onClick={clearTxBanner}
            className="rounded-lg p-1 text-slate-500 hover:bg-white/10 hover:text-white"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  );
}
