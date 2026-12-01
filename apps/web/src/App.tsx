import { lazy, Suspense } from "react";
import { GravityStarfield } from "./components/GravityStarfield";
import { Sidebar } from "./components/Sidebar";
import { TopHeader } from "./components/TopHeader";
import { TxStatusToast } from "./components/TxStatusToast";
import { WalletModal } from "./components/WalletModal";
import { SaturnProvider, useSaturn } from "./context/SaturnContext";
import { DomainsPage } from "./pages/DomainsPage";
import { ExplorerPage } from "./pages/ExplorerPage";
import { LaunchpadPage } from "./pages/LaunchpadPage";
import { NftsPage } from "./pages/NftsPage";
import { PortfolioPage } from "./pages/PortfolioPage";
import { StakingPage } from "./pages/StakingPage";
import { SwapPage } from "./pages/SwapPage";
import { ToolsPage } from "./pages/ToolsPage";

// Layer 2 Access Control: Dynamically code-split so Foundation Admin never ships in the public bundle
const LazyFoundationAdmin = lazy(() => import("./pages/FoundationAdmin"));

function SaturnShell() {
  const { activeSection, isFoundationAdmin } = useSaturn();

  return (
    <div className="relative flex min-h-screen bg-[#06080d] text-slate-100">
      <GravityStarfield />
      <Sidebar />

      <div className="relative z-10 flex min-w-0 flex-1 flex-col">
        <TopHeader />

        <main className="mx-auto w-full max-w-[1440px] flex-1 px-4 py-6 lg:px-8">
          {activeSection === "launchpad" && <LaunchpadPage />}
          {activeSection === "explorer" && <ExplorerPage />}
          {activeSection === "swap" && <SwapPage />}
          {activeSection === "nfts" && <NftsPage />}
          {activeSection === "domains" && <DomainsPage />}
          {activeSection === "staking" && <StakingPage />}
          {activeSection === "tools" && <ToolsPage />}
          {activeSection === "portfolio" && <PortfolioPage />}
          {activeSection === "admin" && isFoundationAdmin && (
            <Suspense
              fallback={
                <div className="glass-card rounded-2xl p-8 text-center text-xs text-slate-400">
                  Loading restricted Foundation Admin module...
                </div>
              }
            >
              <LazyFoundationAdmin />
            </Suspense>
          )}
        </main>
      </div>

      <WalletModal />
      <TxStatusToast />
    </div>
  );
}

export function App() {
  return (
    <SaturnProvider>
      <SaturnShell />
    </SaturnProvider>
  );
}

export default App;
