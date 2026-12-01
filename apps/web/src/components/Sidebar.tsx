import {
  ArrowLeftRight,
  Compass,
  Globe,
  Image as ImageIcon,
  Layers,
  Rocket,
  ShieldAlert,
  UserCircle2,
  Wrench,
} from "lucide-react";
import { useSaturn, type NavSection } from "../context/SaturnContext";

interface NavItem {
  id: NavSection;
  label: string;
  badge?: string;
  icon: React.ComponentType<{ className?: string }>;
}

const PUBLIC_NAV: NavItem[] = [
  { id: "launchpad", label: "Launchpad", badge: "#1 STRN", icon: Rocket },
  { id: "explorer", label: "Token Explorer", icon: Compass },
  { id: "swap", label: "Swap / Liquidity", icon: ArrowLeftRight },
  { id: "nfts", label: "NFTs", badge: "SEP-50", icon: ImageIcon },
  { id: "domains", label: ".xlm Domains", icon: Globe },
  { id: "staking", label: "Staking & DAO", badge: "3x SP", icon: Layers },
  { id: "tools", label: "Stellar Tools", icon: Wrench },
  { id: "portfolio", label: "Portfolio / Claims", icon: UserCircle2 },
];

export function Sidebar() {
  const { activeSection, setActiveSection, isFoundationAdmin } = useSaturn();

  return (
    <aside className="z-20 hidden w-[238px] shrink-0 flex-col border-r border-white/[0.08] bg-[#06080d]/92 backdrop-blur-xl lg:flex">
      {/* 70px Brand Zone strictly aligned with 70px TopHeader */}
      <div className="flex h-[70px] items-center gap-3 border-b border-white/[0.08] px-5">
        <div className="relative flex h-9 w-9 items-center justify-center rounded-xl bg-gradient-to-br from-[#00d4a8]/25 to-[#00d4a8]/5 ring-1 ring-[#00d4a8]/40">
          <svg viewBox="0 0 32 32" className="h-6 w-6 text-[#00d4a8]" fill="none">
            <circle cx="16" cy="16" r="6.5" fill="currentColor" />
            <ellipse
              cx="16"
              cy="16"
              rx="14"
              ry="4.8"
              transform="rotate(-22 16 16)"
              stroke="currentColor"
              strokeWidth="2"
            />
          </svg>
        </div>
        <div>
          <div className="font-display text-base font-bold tracking-tight text-white">SATURN</div>
          <div className="text-[10px] font-medium tracking-wider text-slate-400 uppercase">
            Stellar Super App
          </div>
        </div>
      </div>

      {/* Navigation */}
      <nav className="flex flex-1 flex-col gap-1 p-3">
        {PUBLIC_NAV.map((item) => {
          const Icon = item.icon;
          const active = activeSection === item.id;
          return (
            <button
              key={item.id}
              onClick={() => setActiveSection(item.id)}
              className={`group flex items-center justify-between rounded-xl px-3 py-2.5 text-left text-xs font-medium transition ${
                active
                  ? "bg-[#00d4a8]/12 text-[#00d4a8] ring-1 ring-[#00d4a8]/30"
                  : "text-slate-400 hover:bg-white/[0.04] hover:text-slate-100"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <Icon className={`h-4 w-4 ${active ? "text-[#00d4a8]" : "text-slate-500 group-hover:text-slate-300"}`} />
                <span>{item.label}</span>
              </span>
              {item.badge && (
                <span
                  className={`rounded-md px-1.5 py-0.5 text-[10px] font-semibold ${
                    active ? "bg-[#00d4a8]/20 text-[#00d4a8]" : "bg-white/[0.06] text-slate-400"
                  }`}
                >
                  {item.badge}
                </span>
              )}
            </button>
          );
        })}

        {/* Layer 1 Access Control: Strictly absent from DOM unless connected wallet === Governance.get_admin() */}
        {isFoundationAdmin && (
          <div className="mt-3 border-t border-white/[0.08] pt-3">
            <button
              onClick={() => setActiveSection("admin")}
              className={`flex w-full items-center justify-between rounded-xl px-3 py-2.5 text-left text-xs font-semibold transition ${
                activeSection === "admin"
                  ? "bg-amber-400/15 text-amber-300 ring-1 ring-amber-400/40"
                  : "text-amber-400/80 hover:bg-amber-400/10 hover:text-amber-300"
              }`}
            >
              <span className="flex items-center gap-2.5">
                <ShieldAlert className="h-4 w-4" />
                <span>Foundation Admin</span>
              </span>
              <span className="rounded bg-amber-400/20 px-1.5 py-0.5 text-[9px] uppercase">SEP-10</span>
            </button>
          </div>
        )}
      </nav>

      {/* Protocol Invariant Footer */}
      <div className="border-t border-white/[0.08] p-3.5 text-[11px] text-slate-500">
        <div className="flex items-center justify-between">
          <span>Zero-Watcher Edge</span>
          <span className="font-mono-tabular text-[#00d4a8]">v2.1</span>
        </div>
        <div className="mt-1 text-[10px] text-slate-500">
          100% On-Chain Pull Rewards • Self-Driving TWAP Buybacks
        </div>
      </div>
    </aside>
  );
}
