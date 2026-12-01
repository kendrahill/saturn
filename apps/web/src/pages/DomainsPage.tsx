import { useMemo, useState } from "react";
import { CheckCircle2, Globe, Search, ShieldAlert, ShieldCheck, Sparkles } from "lucide-react";
import { useSaturn } from "../context/SaturnContext";

interface DomainItem {
  label: string;
  owner: string;
  resolvedAddress: string;
  expiresAt: number;
  epoch: number;
  isPrimary: boolean;
}

const RESERVED = new Set(["saturn", "strn", "admin", "root", "xlm"]);

function validateRfc1123Label(raw: string): { ok: true; clean: string } | { ok: false; reason: string } {
  const clean = raw.trim().toLowerCase().replace(/\.xlm$/, "");
  if (clean.length < 3 || clean.length > 32) {
    return { ok: false, reason: "Must be 3–32 characters (1–2 char names reserved)" };
  }
  if (!/^[a-z0-9-]+$/.test(clean)) {
    return { ok: false, reason: "Strict RFC-1123 ASCII only: lowercase [a-z0-9-]" };
  }
  if (clean.startsWith("-") || clean.endsWith("-")) {
    return { ok: false, reason: "Cannot start or end with a hyphen '-'" };
  }
  if (clean.length >= 4 && clean[2] === "-" && clean[3] === "-") {
    return { ok: false, reason: "Punycode / IDNA homoglyph prefix (bytes[2..4] == '--') blocked" };
  }
  if (RESERVED.has(clean)) {
    return { ok: false, reason: "System protocol name reserved" };
  }
  return { ok: true, clean };
}

function annualUsdForLen(len: number): number {
  if (len === 3) return 80;
  if (len === 4) return 40;
  if (len === 5) return 20;
  return 10;
}

function multiYearDiscountPct(years: number): number {
  if (years <= 1) return 0;
  if (years === 2) return 5;
  if (years === 3) return 10;
  if (years === 4) return 12.5;
  if (years === 5) return 15;
  if (years <= 9) return 20;
  return 25;
}

export function DomainsPage() {
  const { walletAddress, xlmUsdPrice, markets, holderDiscountPct, runSimulatedTwoStepTx } =
    useSaturn();

  const [query, setQuery] = useState("cosmonaut");
  const [years, setYears] = useState(3);
  const [payInStrn, setPayInStrn] = useState(true);
  const [domains, setDomains] = useState<DomainItem[]>([
    {
      label: "saturnian",
      owner: walletAddress || "GSATURN7USER",
      resolvedAddress: walletAddress || "GSATURN7USER",
      expiresAt: Math.floor(Date.now() / 1000) + 86_400 * 312,
      epoch: 1,
      isPrimary: true,
    },
    {
      label: "soroban",
      owner: "GOTHER7USER000000000000000000000000000000000000000000002",
      resolvedAddress: "GOTHER7USER000000000000000000000000000000000000000000002",
      expiresAt: Math.floor(Date.now() / 1000) + 86_400 * 620,
      epoch: 1,
      isPrimary: false,
    },
  ]);

  const strn = markets.find((m) => m.isStrn) ?? markets[0];
  const validation = useMemo(() => validateRfc1123Label(query), [query]);

  const existing = useMemo(() => {
    if (!validation.ok) return null;
    return domains.find((d) => d.label === validation.clean) ?? null;
  }, [domains, validation]);

  const pricing = useMemo(() => {
    if (!validation.ok) return null;
    const baseUsd = annualUsdForLen(validation.clean.length) * years;
    const multiDisc = multiYearDiscountPct(years);
    const afterMulti = baseUsd * (1 - multiDisc / 100);
    const afterHolder = afterMulti * (1 - holderDiscountPct / 100);
    const xlmCost = afterHolder / xlmUsdPrice;
    const strnUsd = strn.twap30mXlm * xlmUsdPrice;
    // Additional 20% multiplicative STRN discount (up to 40% total savings on 10yr!)
    const strnCost = (afterHolder * 0.8) / (strnUsd || 0.01);
    const totalSavingsPct = Math.round((1 - (payInStrn ? 0.8 : 1) * (1 - multiDisc / 100)) * 100);
    return { baseUsd, multiDisc, xlmCost, strnCost, totalSavingsPct };
  }, [validation, years, holderDiscountPct, xlmUsdPrice, strn.twap30mXlm, payInStrn]);

  const handleRegister = async () => {
    if (!validation.ok || existing || !pricing) return;
    const label = validation.clean;
    await runSimulatedTwoStepTx(
      `Register ${label}.xlm (${years}yr in ${payInStrn ? "STRN -20%" : "XLM"})`,
      undefined,
      () => {
        setDomains((prev) => [
          {
            label,
            owner: walletAddress || "GSATURN7USER",
            resolvedAddress: walletAddress || "GSATURN7USER",
            expiresAt: Math.floor(Date.now() / 1000) + years * 31_536_000,
            epoch: 1,
            isPrimary: false,
          },
          ...prev,
        ]);
      },
    );
  };

  return (
    <div className="space-y-6">
      <div>
        <div className="flex items-center gap-2 text-xs font-medium text-[#00d4a8]">
          <Globe className="h-3.5 w-3.5" />
          <span>SEP-50 Domain NFTs • Reflector XLM/USD + STRN 30m TWAP • Anti-Punycode RFC-1123</span>
        </div>
        <h1 className="font-display mt-1 text-2xl font-bold text-white">.xlm Domain Registry</h1>
        <p className="mt-1 text-xs text-slate-400">
          Set an active primary <code className="text-[#00d4a8]">.xlm</code> domain for live
          bidirectional reverse resolution and a stackable{" "}
          <strong className="text-[#00d4a8]">+5% ecosystem fee discount</strong>.
        </p>
      </div>

      {/* Search & Register Card */}
      <div className="glass-card rounded-2xl p-6">
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-4 h-5 w-5 -translate-y-1/2 text-slate-500" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search a .xlm name (e.g. satoshi, cosmos, xn--blocked)"
            className="font-mono-tabular w-full rounded-xl border border-white/[0.12] bg-[#06080d] py-3.5 pr-20 pl-12 text-base font-semibold text-white focus:border-[#00d4a8] focus:outline-none"
          />
          <span className="font-mono-tabular pointer-events-none absolute top-1/2 right-4 -translate-y-1/2 text-sm font-bold text-[#00d4a8]">
            .xlm
          </span>
        </div>

        <div className="mt-4">
          {!validation.ok ? (
            <div className="flex items-center gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-3 text-xs text-rose-300">
              <ShieldAlert className="h-4 w-4 shrink-0" />
              <span>Rejected by RFC-1123 / Anti-Punycode guard: {validation.reason}</span>
            </div>
          ) : existing ? (
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-400/30 bg-amber-400/10 px-4 py-3 text-xs text-amber-200">
              <span>
                <strong>{existing.label}.xlm</strong> is registered (Epoch #{existing.epoch}) until{" "}
                {new Date(existing.expiresAt * 1000).toLocaleDateString()}.
              </span>
              <span className="font-mono-tabular text-[11px]">30d grace renew-only lock active</span>
            </div>
          ) : pricing ? (
            <div className="space-y-4 rounded-xl border border-[#00d4a8]/30 bg-[#00d4a8]/[0.04] p-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2">
                  <CheckCircle2 className="h-5 w-5 text-[#00d4a8]" />
                  <span className="font-display text-lg font-bold text-white">
                    {validation.clean}.xlm
                  </span>
                  <span className="rounded-md bg-[#00d4a8]/20 px-2 py-0.5 text-[10px] font-semibold text-[#00d4a8]">
                    AVAILABLE
                  </span>
                </div>
                <span className="inline-flex items-center gap-1 text-xs text-[#00d4a8]">
                  <Sparkles className="h-3.5 w-3.5" /> Save up to {pricing.totalSavingsPct}%
                </span>
              </div>

              <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
                <div>
                  <label className="text-[11px] text-slate-400">
                    Duration: <strong className="text-white">{years} Year{years > 1 ? "s" : ""}</strong>{" "}
                    (-{pricing.multiDisc}%)
                  </label>
                  <input
                    type="range"
                    min={1}
                    max={10}
                    value={years}
                    onChange={(e) => setYears(Number(e.target.value))}
                    className="mt-2 w-full accent-[#00d4a8]"
                  />
                </div>
                <div className="flex items-center gap-2">
                  <button
                    onClick={() => setPayInStrn(true)}
                    className={`flex-1 rounded-xl border py-2.5 text-xs font-semibold transition ${
                      payInStrn
                        ? "border-[#00d4a8] bg-[#00d4a8]/15 text-[#00d4a8]"
                        : "border-white/10 bg-[#06080d] text-slate-400"
                    }`}
                  >
                    Pay STRN (-20%)
                  </button>
                  <button
                    onClick={() => setPayInStrn(false)}
                    className={`flex-1 rounded-xl border py-2.5 text-xs font-semibold transition ${
                      !payInStrn
                        ? "border-[#00d4a8] bg-[#00d4a8]/15 text-[#00d4a8]"
                        : "border-white/10 bg-[#06080d] text-slate-400"
                    }`}
                  >
                    Pay XLM
                  </button>
                </div>
                <div className="flex items-center justify-between rounded-xl bg-[#06080d]/90 px-4 py-2">
                  <span className="text-[11px] text-slate-400">Total Cost</span>
                  <span className="font-mono-tabular text-sm font-bold text-[#00d4a8]">
                    {payInStrn
                      ? `${pricing.strnCost.toLocaleString(undefined, { maximumFractionDigits: 1 })} STRN`
                      : `${pricing.xlmCost.toLocaleString(undefined, { maximumFractionDigits: 2 })} XLM`}
                  </span>
                </div>
              </div>

              <button onClick={handleRegister} className="saturn-cta w-full rounded-xl py-3 text-xs">
                Register {validation.clean}.xlm ({years}yr) via XLMRegistry
              </button>
            </div>
          ) : null}
        </div>
      </div>

      {/* Domain Manager */}
      <div className="glass-card rounded-2xl p-6">
        <h2 className="font-display text-base font-bold text-white">Your .xlm Domains &amp; Records</h2>
        <p className="mt-0.5 text-xs text-slate-400">
          Resolver payloads capped at &lt;= 512 bytes. Transfers automatically lock on expiry (`now &gt;= expires_at`).
        </p>
        <div className="mt-4 space-y-2.5">
          {domains.map((d) => (
            <div
              key={d.label}
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-white/[0.08] bg-[#06080d]/85 px-4 py-3 text-xs"
            >
              <div>
                <div className="flex items-center gap-2">
                  <span className="font-mono-tabular text-sm font-bold text-white">{d.label}.xlm</span>
                  <span className="rounded bg-white/[0.06] px-1.5 py-0.5 font-mono-tabular text-[10px] text-slate-400">
                    Epoch #{d.epoch}
                  </span>
                  {d.isPrimary && (
                    <span className="inline-flex items-center gap-1 rounded bg-[#00d4a8]/15 px-2 py-0.5 text-[10px] font-semibold text-[#00d4a8]">
                      <ShieldCheck className="h-3 w-3" /> Primary (+5% Discount)
                    </span>
                  )}
                </div>
                <div className="mt-0.5 text-[11px] text-slate-500">
                  Expires {new Date(d.expiresAt * 1000).toLocaleDateString()}
                </div>
              </div>
              <div className="flex gap-2">
                {!d.isPrimary && (
                  <button
                    onClick={() =>
                      runSimulatedTwoStepTx(`Set ${d.label}.xlm as Primary Reverse Record`, undefined, () => {
                        setDomains((prev) =>
                          prev.map((x) => ({ ...x, isPrimary: x.label === d.label })),
                        );
                      })
                    }
                    className="rounded-lg border border-[#00d4a8]/40 bg-[#00d4a8]/10 px-3 py-1.5 text-[11px] font-semibold text-[#00d4a8]"
                  >
                    Set Primary
                  </button>
                )}
                <button
                  onClick={() => runSimulatedTwoStepTx(`Renew ${d.label}.xlm (+1 Year)`)}
                  className="rounded-lg border border-white/10 bg-white/[0.05] px-3 py-1.5 text-[11px] text-slate-200 hover:border-white/25"
                >
                  Renew +1yr
                </button>
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
