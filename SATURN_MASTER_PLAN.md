# Saturn — Stellar Web3 Super App: Consolidated Master Specification (v2.1 — Audit-Hardened)

> **Audit-Hardened Implementation Blueprint (v2.1)** — Consolidated architecture, tokenomics, staking calculus, exact `i128` dynamic AMM mechanics, fee schedules, and Soroban engineering specifications for **Saturn** on the Stellar / Soroban network. Incorporates all 25 security, mathematical, and Soroban runtime remediations (`CRIT-01` through `POLISH-02`) prior to Phase 1 contract development.

---

## 1. Vision & Core Flywheel

Saturn is a unified **Stellar Web3 Super App** combining:
1. A fair-launch **SEP-41 Token Launchpad** & **Dynamic-Fee AMM (`SaturnAMM`)**
2. A CoinMarketCap-style **Token Explorer**
3. A **2-Year Loyalty Staking Engine** powered by **Stake Power (`SP`)** & perpetual self-refilling reward pools
4. A no-code **SEP-50 NFT Launchpad & Unified Marketplace**
5. A **`.xlm` Domain Registry** (SEP-50 NFTs with forward/reverse resolution)
6. A **Stellar Utility Suite** (Custom Token Creator, Classic-to-SEP-41 Native SAC Deployer (`FromAsset`), Immutable Token/LP Locker, Airdrop Hub & Inbox, Trustline Reclaimer, Account Merger)

All protocol activity settles primarily in **XLM** (rewarding creators via a pull-based XLM vault and the **Saturn Foundation** in liquid XLM), while **`STRN`** serves as Saturn's flagship token, `SaturnDAO` governance asset, discount utility token, and perpetual buy-and-black-hole value sink.

```mermaid
flowchart LR
    Users["Traders, Creators & Builders"] -->|"XLM & STRN Ecosystem Fees"| Router["FeeRouter Contract"]
    ClassicTools["Trustline Reclaimer & Account Merger"] -->|"Atomic Classic PaymentOp"| GCol["G_COLLECTOR (Classic) -> SAC Sweep"]
    GCol -->|"Swept XLM"| Router
    Router -->|"80% XLM + 50% STRN"| Foundation["Saturn Foundation"]
    Router -->|"20% XLM Queued -> TWAP-Guarded flush_buyback()"| AMM["SaturnAMM (STRN/XLM)"]
    AMM -->|"Bought STRN + 12.5% Token Fee"| BH["BlackHole Contract (Immutable Lock)"]
    Router -->|"50% STRN (.xlm & Spotlight)"| StrnPool["STRN StakingPool (12%/yr + 3.33%/day Drip)"]
    Swaps["Launchpad & AMM Trades"] -->|"Creator XLM Accrued"| CreatorVault["Creator XLM Claim Center (Pull Vault)"]
    Swaps -->|"Token Fee (12.5% Plain SEP-41 Push)"| TokenPools["Token StakingPools"]
    Swaps -->|"Curve 0.20% XLM -> Post-Grad TWAP Drip Queue"| AMM
    ExtApps["Creator External Apps / Games"] -->|"Direct Token Transfer or XLM Buy-In"| TokenPools
    SP["Stake Power (1x->3x Dual-Accumulator; >=72h Utility Warmup)"] -->|"Rewards Share, Pool Fee Vote, DAO & Discounts"| Users
```

---

## 2. Visual Direction, Layout & Access Control

- **Visual Identity**: Deep-space cosmic-fintech. Dark obsidian/void canvas (`#06080d` / `#0b0f17`), crisp glassmorphism cards (`backdrop-filter: blur(12px)`, subtle `1px` borders), tabular numerals for all prices/metrics, and **Saturn Green (`#00d4a8`)** reserved strictly for primary CTAs, live indicators, active states, and positive price curves.
- **Interactive Canvas**: Lightweight HTML5 Canvas / WebGL starfield with a subtle **gravity mouse cursor** effect (particles gently bend toward the cursor without hurting FPS or legibility; respects `prefers-reduced-motion`).
- **Application Shell**:
  - **Top Header (`70px` fixed height)**: Live **`STRN` Price, Market Cap & Black-Holed `%`** ticker, network/RPC health dot, global search (`STRN`/tokens, SEP-50 NFTs, `.xlm` domains, `G...` addresses), and **Connect Wallet** (Freighter, Lobstr, xBull via Stellar Wallets Kit).
  - **Left Sidebar (`70px` top brand zone aligned with header)**:
    1. **Launchpad** (`STRN` permanently pinned **#1**, followed by live bonding curves)
    2. **Token Explorer** (CoinMarketCap-style market table, charts, trust badges & BlackHole metrics)
    3. **Swap / Liquidity** (`SaturnAMM`)
    4. **NFTs** (Unified Marketplace + No-Code SEP-50 Collection Creator)
    5. **`.xlm` Domains** (Search, 1–10yr Register, Explorer, Record Manager)
    6. **Staking & DAO** (`SP` Staking Pools, 3-Day LIFO Power Down, Pool Fee Voter, `SaturnDAO` Proposals)
    7. **Stellar Tools** (SEP-41 Creator, Classic-to-SEP-41 Native SAC Deployer, Immutable Locker, Airdrops, Trustline Reclaimer, Account Merger)
    8. **Portfolio / Profile** (Resolved `.xlm` identity, **Pull-Based Creator XLM Claim Center (`claimable_xlm`)** for Curve `30 bps`, Grad `200 XLM`, AMM `12.5%` XLM, NFT Royalties & `BidEscrow` refund fallbacks, plus Airdrop Inbox)
    9. **Foundation Admin** *(Three-layer access control: strictly hidden from the sidebar, router, and DOM unless the connected wallet matches `Governance.get_admin()`; **dynamically code-split** into a lazy client chunk so admin routes/code never ship in the public bundle; and **every off-chain backend/indexer admin API** is cryptographically gated by **SEP-10 / Ed25519 challenge-signature verification** against on-chain `Governance.get_admin()`).*

---

## 3. System & Smart Contract Architecture

### 3.1 Soroban Smart Contracts (Rust, `decimals = 7` Standard)

| Contract | Role | Core Responsibilities & Hardened Invariants |
| :--- | :--- | :--- |
| **`Governance`** | Timelocked Protocol Admin | Owned by `admin: Address` (**Saturn Foundation**; Stellar multi-sig compatible) with **Two-Step Admin Transfer (`propose_admin` -> `accept_admin`)**, **Hardcoded Protocol Fee Ceilings** (e.g., curve fee `<= 200 bps`, AMM total fee `<= 100 bps`, secondary marketplace fee `<= 500 bps`), and a mandatory **`48h–72h` (`172,800s–259,200s`) On-Chain Timelock** (`queue_upgrade` / `queue_param_change` -> `execute` emitting Soroban diagnostic events) for all WASM upgrades, oracle changes, and fee updates. |
| **`SaturnDAO`** | `STRN` Proposals & Voting | On-chain proposal & voting registry weighted by **`STRN` Stake Power (`SP`)** from lots with **`>= 72h` utility warmup**. Snapshots `proposal.snapshot_total_sp` at `proposal.created_at`, requires `lot.staked_at < proposal.created_at` to vote, locks voter `power_down()` until `max_voted_proposal_end`, stores votes in individual `Persistent` `DataKey::Vote(proposal_id, voter)` entries (never inline `Vec`/`Map`), and refunds the `250 STRN` deposit iff `for_sp >= min(5% of snapshot_total_sp, 50,000 SP) || for_sp > against_sp`. Passed proposals are reviewed/implemented by Saturn Foundation (`Implemented` / `Declined` + tx reference). |
| **`FeeRouter`** | Revenue & Queued Buybacks | Splits incoming protocol **XLM** (`80%` Saturn Foundation / `20%` **always queued** into `buyback_xlm_buffer`—never invoking `SaturnAMM` synchronously inside `route_xlm()` for any caller) and incoming **`STRN`** (`50%` Foundation / `50%` `STRN` `StakingPool`). Standalone permissionless `flush_buyback()` swaps queued XLM -> `STRN` -> `BlackHole` with **sandwich guards**: cap `<= 0.50%` of `STRN/XLM` XLM reserve per flush, `>= 10m` (`600s`) cooldown, and `min_strn_out >= expected_from_30m_twap * 0.98`. *(Optional timelocked `Governance` toggle can route the `20%` XLM share to high-`SP` `STRN` stakers, defaulting to `100%` Buy & `BlackHole`).* |
| **`BlackHole`** | Permanent Token Sink | Minimal, **100% immutable, non-upgradable** vault contract with **zero** `upgrade()`, withdraw, transfer, approve, or burn entrypoints. Tokens sent here remain in fixed `total_supply()` forever while provably locked out of circulation; Launchpad SEP-41 `transfer()` hooks auto-extend `Balance(BlackHole)` `Persistent` TTLs. |
| **`LaunchpadFactory`** | Fair-Launch Engine | Deploys fixed-supply (`decimals = 7`, zero post-genesis mint authority) SEP-41 tokens (auto-extending `BlackHole` & `StakingPool` balance TTLs), runs ceiling-safe monotonic virtual curves (`x0`/`y0` stroop-solvency guaranteed), accrues Creator XLM (`30 bps` + `200 XLM` grad bonus) into pull-based `claimable_xlm[creator]`, manages **20-week weekly vesting** (`5%`/wk), partial-fills & refunds excess XLM at exact net `X_target`, sweeps curve rounding dust (`T_curve - tokens_sold`) to `BlackHole`, locks `100%` LP in non-upgradable `TokenLocker`, and queues the `0.20%` curve XLM buffer into the **Post-Graduation TWAP-Dripped Buyback Queue**. |
| **`SaturnAMM`** | Dynamic & Fixed DEX | Constant-product ($x \cdot y \ge k$) pools stored under individual `Persistent` `DataKey::Pool(pair)` keys. Uses exact **`FEE_DENOM = 10_000_000`** two-sided swap math, pushes `12.5%` `TOKEN` fees to `StakingPool` via plain SEP-41 `TOKEN.transfer` (**never invoking `StakingPool`** and skipping holder discount lookups when `caller` is `StakingPool`, `FeeRouter`, or `LaunchpadFactory`), accrues `12.5%` Creator XLM to pull-based `claimable_xlm[creator]`, and maintains a **`16`-slot circular `Observation` TWAP ring-buffer** (`120s` spacing, `32m` window, updated *before* reserve mutation, with `max(grad_price, current_twap)` 30m post-graduation guard). |
| **`StakingPool`** | Loyalty & Exact Rewards | Manages per-token **Perpetual Decay (`12%/yr` deterministic `no_std` `i128` Padé `(2,2)` math) + `10^12`-scaled `3.33%/day` Fast Exponential Active Stream (`active_fast_reserve`)**, `MIN_EFFECTIVE_SP` (`0.1%` of `T_total`), strict pre-transfer `sync_pool()` invariant, **`14-day` UTC epoch `StakeLot` compaction (`<= 53` lots, `< 4 KiB`)**, **Exact Dual-Accumulator Linear Boost (`I_0`, `I_1` + `53`-slot `maturing_beta` ring-buffer)**, **`72h` utility warmup**, **3-Day LIFO (`Newest-Lots-First`) Power Down** (`<= 8` pending slots or single rolling slot), and `SP`-weighted AMM fee voting. |
| **`NFTFactory` & `Marketplace`** | SEP-50 & `.xlm` Trading | Deploys no-code SEP-50 collections (`lock_collection()` enforcing `ar://` or `ipfs://` URIs; `pause` restricted strictly to primary `mint()`), supports `0 XLM` Free & `< 20 XLM` mints via **additive `0.50 XLM` protocol fee floor**, stores listings & `BidEscrow` offers in individual `Persistent` `DataKey`s, accrues royalties (`0%–10%`) to pull-based `claimable_xlm[creator]`, protects sellers via `min_net_seller_xlm` on `BidEscrow.accept_bid()`, uses `try_transfer` -> `claimable_xlm[bidder]` refund fallback, and validates `.xlm` `expected_epoch` & `expires_at >= now + 7 days`. |
| **`XLMRegistry`** | `.xlm` Naming (SEP-50) | Mints `.xlm` domains (1–10 years, Reflector `XLM/USD` + `SaturnAMM` 30m `STRN/XLM` TWAP), enforces strict **RFC-1123 ASCII & anti-Punycode validation** (`3..=32` bytes in `[a-z0-9-]`, no leading/trailing `-`, `bytes[2..4] != b"--"`), caps `DomainRecord` payloads at `<= 512 bytes`, tracks `registration_epoch: u64` (invalidating stale approvals/listings/bids on post-grace re-registration), blocks `transfer()` when `now >= expires_at`, and enforces live bidirectional checks (`Domain(ReverseRecord(addr)).owner == addr && now < expires_at`) on `resolve_reverse()` and `+5%` fee discounts. |
| **`TokenLocker` & `AirdropHub`** | Immutable Locks & Drops | **`TokenLocker`** is **100% immutable and non-upgradable** (zero `upgrade()` entrypoint, matching `BlackHole`) so graduated LP locks and cliff/linear SEP-41 locks are provably permanent. **`AirdropHub`** powers ~25-recipient chunked multisends and Merkle-root **Airdrop Inbox** campaigns enforcing `claims_processed <= paid_recipient_cap` (unlimited if `100 XLM` max fee paid) plus optional creator `clawback_after >= created_at + 90 days`. |

### 3.2 Acyclic Soroban Call Graph, Classic `G_COLLECTOR` & Off-Chain Infrastructure

- **Strict Acyclic Soroban Call Graph (Zero Re-Entrancy):** Because the Soroban Host VM traps *any* nested re-entry into an active contract frame (including read-only getters), protocol flows are strictly acyclic:
  1. `FeeRouter.route_xlm()` **never** calls `SaturnAMM` synchronously—it always splits `80%` to Foundation and queues `20%` in `buyback_xlm_buffer` for standalone `flush_buyback()`.
  2. `SaturnAMM.swap()` **never** calls `StakingPool`—it pushes the `12.5%` `TOKEN` fee via plain SEP-41 `TOKEN.transfer(amm, staking_pool, fee_tok)`, accrues Creator XLM into pull-based `claimable_xlm[creator]`, and skips holder discount lookups (`StakingPool(STRN)` / `XLMRegistry`) whenever `caller` is `StakingPool`, `FeeRouter`, or `LaunchpadFactory`.
  3. `StakingPool.fund_rewards_xlm()` invokes `SaturnAMM.swap(recipient = staking_pool)` and then calls `sync_pool()` **without** manually adding `bought_tokens` to `tracked_reserves`, letting the SEP-41 excess-balance sweep account for `bought_tokens + fee_tok` exactly once.

```mermaid
sequenceDiagram
    participant Caller as "User / Creator App"
    participant SP as "StakingPool"
    participant AMM as "SaturnAMM"
    participant TOK as "SEP-41 Token"
    participant FR as "FeeRouter"

    Caller->>SP: "fund_rewards_xlm(from, xlm_in, min_out)"
    SP->>AMM: "swap(XLM -> TOKEN, recipient=SP) [skips discount lookup]"
    AMM->>TOK: "transfer(AMM -> SP, bought_tok + 12.5% staking_fee)"
    AMM->>TOK: "transfer(AMM -> BlackHole, 12.5% bh_fee)"
    AMM->>AMM: "claimable_xlm[creator] += 12.5% creator_xlm (Pull Vault)"
    AMM->>FR: "route_xlm(12.5% router_xlm) [queues 20% in buffer; no AMM call]"
    AMM-->>SP: "returns bought_tok"
    SP->>SP: "sync_pool() sweeps excess once (zero double-count)"
```

- **Classic Stellar Operations, `G_COLLECTOR` Bridge & Native SAC Deployer:**
  - Stellar consensus limits Soroban `InvokeHostFunctionOp` to **strictly `1` operation per transaction** and rejects Soroban `C...` contract Strkeys in Classic `PaymentOp`.
  - **Trustline Reclaimer:** Bundles `<= 90 × ChangeTrustOp(limit=0)` (skipping trustlines with open DEX offers or LP shares) `+ 1 × Classic PaymentOp(dest = G_COLLECTOR, fee)` inside **one atomic Classic transaction** (`<= 91` ops).
  - **Account Merger:** Pre-checks `subentryCount == 0` and bundles `1 × Classic PaymentOp(dest = G_COLLECTOR, fee)` **before** `1 × AccountMergeOp` in **one atomic 2-op Classic transaction**. When the merged account holds `< 2.5 XLM`, the fee caps at **`min(2.0 XLM, 10% of merged XLM)`** (or the surviving destination account sponsors the `2.0 XLM` `PaymentOp`).
  - **`G_COLLECTOR` Sweep:** A dedicated Classic **`G_COLLECTOR`** account (Foundation threshold-signed / automated keeper) periodically sweeps accumulated XLM into `FeeRouter.route_xlm()` via Soroban SAC `transfer`.
  - **Classic-to-SEP-41 Native SAC Deployer (`FromAsset`):** Invokes Soroban's native `deploy_stellar_asset_contract_v2` (`FromAsset`)—**never** a custom lock-and-mint bridge—giving any Classic asset native `1:1` SEP-41 compatibility with zero bridge custody risk.
- **Two-Stage Paid Arweave Pipeline & Metered Quotas:**
  - **Stage 1 (24h Staging):** All token icons, NFT media, and JSON metadata upload first to zero-egress temporary object storage (`24h` TTL) bound to content `SHA-256` hashes—preventing `$0` off-chain signature or account-merge loops from draining Arweave wallets.
  - **Stage 2 (Post-Tx Permanent Pin):** The backend pins staged bundles to Arweave (`ar://`) **only after** indexing the confirmed on-chain `50 XLM` token/collection creation transaction.
  - **Storage Quotas:** Token launches include `<= 2 MB` icon + metadata; the `50 XLM` NFT Collection deploy fee includes **`<= 25 MB` aggregate Arweave storage** (collections exceeding `25 MB` pay an on-chain per-MB XLM overage surcharge priced dynamically via Reflector `XLM/USD`, or supply their own pre-pinned `ar://` / `ipfs://` manifests).
- **Indexer, TTL Keeper & 2-Tx `RestoreFootprintOp` UX:**
  - PostgreSQL/TimescaleDB event indexer powers real-time candlesticks, holder tables, and Airdrop Inbox alerts.
  - A **Soroban TTL Keeper** periodically renews multi-year `.xlm` domains (`DomainRecord` capped at `<= 512 bytes` for pennies-per-year rent) and active contract instances.
  - Launchpad SEP-41 `transfer()` hooks auto-extend `Persistent` TTLs on `Balance(BlackHole)` and `Balance(StakingPool)` so low-volume pools never brick on archived sink balances.
  - Because Soroban forbids combining `RestoreFootprintOp` with `InvokeHostFunctionOp` in one transaction, frontend wallet flows automatically prompt a clean **2-tx sequence (`Tx 1: RestoreFootprintOp` -> `Tx 2: InvokeHostFunctionOp`)** whenever RPC simulation returns `restorePreamble`.

---

## 4. Tokenomics & Bonding Curve Mathematics

### 4.1 Fixed Supply, Ceiling-Safe Stroop Solvency & Exact Graduation Continuity

Every Launchpad token and `STRN` mints **100% of its fixed supply once at deployment** (`Mint Authority` does not exist post-genesis) and uses `decimals = 7` (`10^7` stroops).

For a virtual constant-product bonding curve $(x_0 + \Delta X)(y_0 - \Delta Y) = x_0 y_0$ graduating into a real constant-product `SaturnAMM` pool ($P_{\text{amm}} = X_{\text{amm}} / T_{\text{amm}}$) with **zero graduation price jump ($P_{\text{end}} = P_{\text{amm}}$)**, the genesis-to-graduation price multiplier is:

$$\frac{P_{\text{end}}}{P_{\text{start}}} = \left(\frac{X_{\text{amm}}}{X_{\text{raised}}} \cdot \frac{T_{\text{curve}}}{T_{\text{amm}}}\right)^2$$

| Parameter | Standard Launchpad Token (`1,000,000,000`) | Flagship `STRN` (`21,000,000`) |
| :--- | :--- | :--- |
| **Positioning** | Permissionless community launches | Launched first; permanently pinned **#1** on Launchpad |
| **Bonding Curve ($T_{\text{curve}}$)** | **`50%` (`500,000,000`)** | **`38.10%` (`8,000,000`)** |
| **Saturn AMM Pool ($T_{\text{amm}}$)** | **`15%` (`150,000,000`)** | **`14.29%` (`3,000,000`)** |
| **Staking Pool Seed ($S_0$)** | **`30%` (`300,000,000`)** *(in `StakingPool`)* | **`23.81%` (`5,000,000`)** *(in `StakingPool`)* |
| **Creator / Foundation Vesting** | **`5%` (`50,000,000`)** — `2.5M / wk` × 20 wks | **`23.81%` (`5,000,000`)** — `250k STRN / wk` × 20 wks |
| **Curve Graduation Target (Net `x_raised`)** | **`30,000 XLM`** net inside curve *(no per-wallet caps)* | **`50,000 XLM`** net inside curve *(no per-wallet caps)* |
| **Graduation Fee** | **`2.0%` (`600 XLM`)** -> `29,400 XLM` seeds AMM | **`0.0%` (`0 XLM`)** -> `50,000 XLM` seeds AMM |
| **Ceiling-Safe Virtual Reserves ($x_0$ / $y_0$)** | **`132_352_941_177`** stroops (`13,235.2941177 XLM`) / **`7_205_882_352_950_000`** stroops (`720,588,235.2950000 TOK`) | **`300_000_000_000`** stroops (`30,000.0000000 XLM`) / **`128_000_000_000_000`** stroops (`12,800,000.0000000 STRN`) |
| **Start Price -> Grad Price** | `0.00001837 XLM` -> **`0.00019600 XLM`** (**`10.67x`**) | `0.002344 XLM` -> **`0.016667 XLM`** (**`7.11x`**) |
| **Graduation Arbitrage Gap** | **`0.00%` (`P_end == P_amm`, `3e-10%` stroop precision)** | **`0.00%` (`P_end == P_amm` integer-exact)** |
| **Curve `0.20%` Buyback Buffer** | **Post-Graduation TWAP-Dripped Queue** -> `BlackHole` | **Post-Graduation TWAP-Dripped Queue** -> `BlackHole` |
| **Graduated LP Handling** | `100%` initial LP permanently locked in **non-upgradable `TokenLocker`** (`0 XLM`) | `100%` initial LP permanently locked in **non-upgradable `TokenLocker`** |

### 4.2 Exact Curve Trade Rounding, Partial-Fill Graduation & Anti-MEV Buyback Queue

- **Stroop-Solvent Virtual Reserves:** Standard `1B` exact rationals ($225,000/17$ XLM, $12.25\times 10^9 / 17$ TOK) would overflow $T_{\text{curve}}$ by `5,441` stroops if truncated downward. Using ceiling-safe **`x0 = 132_352_941_177` stroops** and **`y0 = 7_205_882_352_950_000` stroops** guarantees **exact `0` stroop overflow** at `X_raised = 300_000_000_000` stroops (`5,000,000,000,000,000` stroops max output) while preserving $P_{\text{end}} = 0.0001959999999995\text{ XLM}$ (`3e-10%` precision against $P_{\text{amm}} = 0.000196\text{ XLM}$).
- **Monotonic Reserve Pricing & Dust Sweep:** Curves store `(x_cur, y_cur)` initialized to `(x0, y0)` and enforce ceiling division in favor of pool solvency:
  - **Buy (`dx_net` after `1.00%` fee):** `y_new = ceil(x_cur * y_cur / (x_cur + dx_net))`, `dy_out = y_cur - y_new`, `require!(dy_out > 0)`.
  - **Sell (`dy_in` tokens):** `x_new = ceil(x_cur * y_cur / (y_cur + dy_in))`, `dx_gross = x_cur - x_new`, `require!(dx_gross > 0)` (then deduct `1.00%` fee from `dx_gross`).
  - Because `x_cur * y_cur` monotonically increases across all trades, `tokens_sold <= T_curve` is unconditionally guaranteed; any residual rounding dust `T_curve - tokens_sold >= 0` at graduation is swept directly to **`BlackHole`**.
- **Net `x_raised` Target & Atomic Partial-Fill:** `30,000 XLM` (`50,000 XLM` for `STRN`) is **net `x_raised`** inside the curve (`30,303.0303031 XLM` gross buyer spend with zero sells). When a final buy's `dx_net` would cross `X_target`, the contract partial-fills `dx_accepted = X_target - x_raised`, charges the `1.00%` fee strictly on `ceil(dx_accepted * 10000 / 9900)`, refunds excess XLM to the buyer, and atomically executes `graduate()`.
- **Post-Graduation TWAP-Dripped Buyback Queue (Zero Sniper Extraction):** `graduate()` **never** executes a single-shot atomic market-buy with the accumulated `0.20%` curve XLM buffer (which would break `P_end == P_amm` and leak value to MEV snipers). Instead, `SaturnAMM` opens at exact **`0.00%` arbitrage gap (`P_end == P_amm`)** while the `0.20%` buffer enters a **Post-Graduation TWAP-Dripped Buyback Queue**: each permissionless flush buys at most **`<= 0.50%` of the pool's XLM reserve**, rate-limited to **`>= 15 minutes` (`900s`) between flushes**, guarded by **`spot <= twap_30m * 1.02`**, and locks `100%` of bought tokens in **`BlackHole`**.

---

## 5. Staking Engine: Perpetual Decay Pool + 2-Year Stake Power (`SP`)

Applies identically to **`STRN`** and **every graduated Launchpad token** (staking activates automatically upon curve graduation).

### 5.1 Deterministic `12%/yr` Decay, `3.33%/day` Fast Exponential Stream & Accounting Invariants

- **Two Complementary Funding Layers:**
  1. **Genesis Endowment (`30%` = `300,000,000` Launchpad tokens / `5,000,000 STRN`):** Releases `12% / year` of its remaining `unreleased_reserve` (`~0.03505% / day`, ~5.4-year half-life; `52.8%` remains at Yr 5, `27.8%` at Yr 10, `7.8%` at Yr 20).
     - **Deterministic `no_std` `i128` Decay Math:** Because Soroban WASM forbids floating-point (`f64`), elapsed time `dt` seconds (`YEAR = 31_536_000`, $\lambda = -\ln(0.88) \approx 0.12783337151$) decays `unreleased_reserve` deterministically by looping `reserve = reserve * 88 / 100` for each full `YEAR`, then multiplying by the **`10^12`-scaled Padé `(2,2)` rational approximation** of $e^{-\lambda \cdot dt / 31\_536\_000}$:
       $$e^{-u} \approx \frac{12 - 6u + u^2}{12 + 6u + u^2} \quad \left(\text{max error} < 5 \times 10^{-8},\; O(1)\text{ integer ops, time-additive}\right)$$
  2. **Continuous Trading Fees & External App Revenue:**
     - **Ongoing AMM Swap Fees:** `12.5%` of every Launchpad/`STRN` AMM swap fee (on the `TOKEN` leg) is transferred via plain SEP-41 `transfer` into `StakingPool` (plus `50%` of `.xlm` and Spotlight `STRN` fees for `STRN`).
     - **Permissionless Creator / External App Revenue Sharing:** Creators and third-party dApps can fund `StakingPool` in three ways:
       1. `fund_rewards(from, token_amount)` — deposits `TOKEN` directly as staking rewards.
       2. `fund_rewards_xlm(from, xlm_amount, min_out)` — swaps XLM for `TOKEN` on `SaturnAMM` with **`recipient = staking_pool`** and invokes `sync_pool()` **without** manually adding `bought_tokens` to `tracked_reserves`, so the SEP-41 excess-balance sweep captures `bought_tokens + fee_tok` exactly once (preventing `2x` double-counting).
       3. **Zero-Integration Direct SEP-41 `transfer()` Sweep** — `StakingPool` tracks `expected_balance = total_staked_principal + pending_power_downs + tracked_reserves`; any excess `TOKEN` sent via plain SEP-41 transfer is swept automatically on `sync_pool()`.
- **`50%` Fast Exponential Active Stream (`3.33%/day`, `10^12`-Scaled) + `50%` Perpetual Reserve:**
  - Every swept or funded reward deposit splits **`50%` into `active_fast_reserve: i128` (scaled at `10^12`)** and **`50%` into `unreleased_reserve`** (`12%/yr` multi-decade floor).
  - `active_fast_reserve` drips continuously at **`3.33% / day`** ($\lambda_{\text{fast}} = 1 / 2,592,000\text{ s}^{-1}$, ~20.4-day half-life via the same `10^12` Padé `(2,2)` integer kernel). Scaling by `10^12` guarantees **zero `stroops/sec` truncation** even on `1-stroop` micro-swaps, requires strictly **$O(1)$ storage**, and eliminates Synthetix `period_finish` dust-swap dilution.
- **Pre-Transfer Principal Safety & `MIN_EFFECTIVE_SP` Floor:**
  - **Pre-Transfer `sync_pool()` Invariant:** In `stake(user, amount)`, `sync_pool()` **must** execute *before* `token.transfer(user, pool, amount)` and increment `total_staked_principal += amount` immediately after, ensuring staked principal can never be swept as external reward revenue. `init_pool()` initializes `unreleased_reserve = seed_amount` atomically.
  - **`VIRTUAL_SP_FLOOR` (`MIN_EFFECTIVE_SP`):** Reward distribution uses `effective_total_sp = max(total_sp, MIN_EFFECTIVE_SP)` where **`MIN_EFFECTIVE_SP = 0.1%` of `T_total`** (`1,000,000 TOK` for Standard `1B`; `21,000 STRN` for `STRN`). Whenever `total_sp < MIN_EFFECTIVE_SP`, only `total_sp / MIN_EFFECTIVE_SP` of released emissions credits staker accumulators while the unallocated `(1 - total_sp / MIN_EFFECTIVE_SP)` fraction stays inside reserves—eliminating `total_sp == 0` division-by-zero panics and `1-stroop` first-staker snipes.
- **Post-Graduation `0.20%` Curve Buyback -> `BlackHole`:**
  - Because `StakingPool` starts seeded with `30%` (`300M` tokens) at graduation, the `0.20%` curve XLM buffer flows into the **Post-Graduation TWAP-Dripped Buyback Queue** (`<= 0.50%` pool XLM reserve per flush, `>= 15m` interval, `spot <= twap_30m * 1.02`), locking `100%` of bought tokens in **`BlackHole`** with zero graduation price discontinuity (`P_end == P_amm`).

### 5.2 `14-Day` Epoch Compaction, Dual-Accumulator Boost (`I_0`, `I_1`), LIFO Power Down & `72h` Warmup

- **2-Year Linear Multiplier Curve (`1.0x` -> `3.0x` Cap at `730 Days`):**
  Every staked token starts at **`1.00x`** on Day 0, gains **`+1.00x` per year** (`2.00x` at 365 days), and caps at **`3.00x` max** at **2 years (`730 days` = `63,072,000s`)**:
  $$M(d) = 1.0 + 2.0 \times \frac{\min(d,\; T_{730})}{T_{730}}, \qquad SP_{\text{lot}}(t) = a_i \cdot M(t - t_{0,i})$$
- **`14-Day` Bi-Weekly Epoch `StakeLot` Compaction (`<= 53` Entries, `< 4 KiB` XDR):**
  - Each user's `Persistent` state stores `matured_amount: i128` (tokens aged `>= 730 days` at permanent `3.00x`) plus `lots: Vec<StakeLot { epoch, amount, staked_at }>`, where stakes are merged by **`14-day` UTC epochs (`epoch = ts / 1_209_600`)**.
  - Because `ceil(730 / 14) = 53`, unmatured `lots` are **mathematically bounded to `<= 53` entries (`< 4 KiB` XDR)**—permanently immune to Soroban's `64 KiB` entry limit. Stakes added within the active 14-day epoch merge via volume-weighted timestamp: `new_ts = (old_amt * old_ts + add_amt * now) / (old_amt + add_amt)`.
- **Exact Dual-Accumulator Linear Boost (`I_0`, `I_1` + `53`-Slot Global Maturity Ring-Buffer):**
  - Every unmatured lot has affine Stake Power $SP_i(t) = \alpha_i + \beta_i t$, with intercept $\alpha_i = a_i\left(1 - \frac{2 t_{0,i}}{T_{730}}\right)$ and slope $\beta_i = \frac{2 a_i}{T_{730}}$.
  - Globally, `StakingPool` maintains aggregate active `total_alpha`, `total_beta`, `total_matured_sp`, and a compact **`53`-slot global maturity ring-buffer `maturing_beta[epoch % 53]`** that converts maturing epoch slopes into constant `3.0x` `SP` at each 14-day boundary—yielding exact global $S(t) = \max(\text{total\_sp}(t),\; \text{MIN\_EFFECTIVE\_SP})$ at every second.
  - Tracking two `10^18`-scaled global accumulators:
    $$I_0 = \sum \frac{\Delta R}{S(t)}, \qquad I_1 = \sum \frac{t \cdot \Delta R}{S(t)}$$
    settles each user's exact continuous reward integral in **$O(1)$** via $\Delta R_{\text{user}} = \alpha_{\text{user}} \Delta I_0 + \beta_{\text{user}} \Delta I_1 + SP_{\text{matured}} \Delta I_0$ (split cleanly at any lot's exact maturity boundary). **Passive multi-year holders and daily cron syncers earn 100% identical rewards and vote weight.**
- **3-Day LIFO (`Newest-Lots-First`) Power Down:**
  - Calling `power_down(unstake_amount)` pops/subtracts `unstake_amount` starting from the **youngest `StakeLot`s first** (`lots.pop_back()`), touching `3.0x` `matured_amount` **last**—using exact integer subtraction (**zero division/rounding drift**, **100% Sybil-neutral** across single-wallet vs. multi-wallet staking).
  - Unstaking immediately removes the withdrawn lots' `SP`, halts reward accrual on those tokens, and unlocks withdrawal after **72 hours (`259,200s`)**. Active `pending_power_downs` are strictly capped at **`<= 8` entries** (or merged into a single rolling `(pending_amount, unlock_at = now + 259_200)` slot) to guarantee bounded entry size.
- **Anti-Flash-Stake `72h` Utility Warmup & `SaturnDAO` Vote Locks:**
  - **Day-0 `1.0x` staking yield starts immediately**, while a `StakeLot` must reach **`age >= 72 hours` (`259,200s`)** before its `SP` counts toward **Ecosystem Fee Discounts**, **AMM Fee Voting**, or **`SaturnDAO` Proposals/Voting**.
  - `SaturnDAO` snapshots `proposal.snapshot_total_sp` at `proposal.created_at`, accepts votes only from lots with `lot.staked_at < proposal.created_at` (blocking Wallet A -> Wallet B hop voting), and blocks `power_down()` until `now >= user.locked_until_proposal_end`.
  - **Triple Utility of `STRN` `SP`:** (1) `STRN` staking yield share, (2) `SaturnDAO` proposals (`>= 10,000 SP` utility-warmed) & `STRN/XLM` AMM fee voting, and (3) Ecosystem Fee Discount Tiers (`Orbit >= 1k SP`, `Ring >= 10k SP`, `Titan >= 50k SP` — reachable with `16,667 STRN` staked for 2 years).

---

## 6. `SaturnAMM`: Dynamic `SP`-Voted Fees, Exact `FEE_DENOM = 10_000_000` Math & `16`-Slot TWAP

### 6.1 Graduated Launchpad Pools (Including `STRN/XLM`)

- **Adjustable Fee Bounds:** **`0.30%` (`30 bps`) minimum** to **`1.00%` (`100 bps`) maximum** (graduation default: **`0.50%` / `50 bps`**).
- **Continuous `SP`-Weighted Fee Voting:** Each staker with `>= 72h` warmed `SP` sets a preferred fee `f_i` in `[30, 100]` bps (default `50` bps); `SaturnAMM` pulls the clamped `SP`-weighted average at most once per hour.
- **Exact Two-Sided Swap Algebra (`FEE_DENOM = 10_000_000`, `x * y >= k`):**
  To eliminate sub-basis-point truncation (e.g., `12.5%` of `31 bps` = `3.875 bps`), `SaturnAMM` uses **`D = FEE_DENOM = 10_000_000`** (`1 bps = 1,000` units), making `12.5%` of any `F_bps` in `30..=100` the **exact integer `q = F_bps * 125`**. Holder discounts (`disc_pct` in `0..=35`, skipped when `caller` is `StakingPool`, `FeeRouter`, or `LaunchpadFactory`) reduce **only** `FeeRouter`'s XLM stroop share so LP, Creator, `StakingPool`, and `BlackHole` shares never shrink:
  - **Exact BUY (`dx_in` XLM -> `TOKEN`):**
    1. `creator_xlm = (dx_in * q) / D` -> accrued into pull vault **`claimable_xlm[creator]`**
    2. `router_xlm_base = (dx_in * q) / D`; `router_xlm = (router_xlm_base * (100 - disc_pct)) / 100` -> sent to **`FeeRouter.route_xlm()`** *(user pays `dx_in - (router_xlm_base - router_xlm)` net)*
    3. `dx_into_pool = dx_in - creator_xlm - router_xlm_base` (`== dx_in * (D - 2 * q) / D`)
    4. `dx_priced = (dx_in * (D - 6 * q)) / D` *(leaves `50%` of `F` = `4 * q / D` unpriced inside pool reserve `X`!)*
    5. `dy_gross = (Y0 * dx_priced) / (X0 + dx_priced)` (floor division $\implies X_1 = X_0 + \text{dx\_into\_pool},\; Y_1 = Y_0 - \text{dy\_gross} \implies X_1 Y_1 > X_0 Y_0$ strictly)
    6. `staking_tok = (dy_gross * q) / (D - 6 * q)` -> plain SEP-41 `TOKEN.transfer(amm, staking_pool, staking_tok)`
    7. `blackhole_tok = (dy_gross * q) / (D - 6 * q)` -> plain SEP-41 `TOKEN.transfer(amm, black_hole, blackhole_tok)`
    8. `user_tok_out = dy_gross - staking_tok - blackhole_tok`
  - **Exact SELL (`dy_in` `TOKEN` -> XLM):** Symmetric — `staking_tok = (dy_in * q) / D` and `blackhole_tok = (dy_in * q) / D` transfer out on input (`dy_into_pool = dy_in - staking_tok - blackhole_tok`, `dy_priced = (dy_in * (D - 6 * q)) / D`); `dx_gross = (X0 * dy_priced) / (Y0 + dy_priced)`; `creator_xlm = (dx_gross * q) / (D - 6 * q)` accrues to `claimable_xlm[creator]`, `router_xlm_base = (dx_gross * q) / (D - 6 * q)` applies `(100 - disc_pct) / 100`, and `user_xlm_out = dx_gross - creator_xlm - router_xlm`.
  - **Wash-Trade Safety:** Even with `Titan + .xlm` (`35%` discount), a Creator's irreversible trade loss is `50%` (LP) + `25%` (`StakingPool` + `BlackHole`) + `0.65 * 12.5%` (`FeeRouter`) = **`83.125%` of `F`** (`>= 24.94 bps > 0`), preventing profitable self-trading.

*Example at `1.00%` (`F_bps = 100`, `q = 12,500`) on a `10,000 XLM` Buy:* `50 bps` (`50 XLM` eq.) compounds inside AMM LPs | `12.5 bps` (`TOKEN`) pushes to `StakingPool` | `12.5 bps` (`TOKEN`) locks in `BlackHole` | `12.5 bps` (`12.5 XLM`) accrues to Creator `claimable_xlm` | `12.5 bps` (`12.5 XLM` before holder discount) routes to `FeeRouter`.

### 6.2 Standard Non-Launchpad Pools (e.g., `USDC/XLM`, Native SAC Pairs)

- **Fixed Swap Fee:** **`0.30%` (`30 bps`)** -> **`0.25%` (`25 bps`)** stays in pool for LPs + **`0.05%` (`5 bps`)** goes to **`FeeRouter`** (non-XLM pairs collect input SEP-41 tokens into `FeeRouter` for queued threshold conversion). Every pool is stored under its own `Persistent` `DataKey::Pool(pair)` entry.

### 6.3 `16`-Slot Circular TWAP Ring-Buffer & Reflector `XLM/USD` Oracle Leg

- **Manipulation-Resistant On-Chain 30-Min TWAP:** `SaturnAMM` stores a **`16`-slot circular `Observation { ts: u64, cum_price: i128 }` ring-buffer** per tracked pool (`>= 120s` observation spacing, `32-minute` horizon, `< 512 bytes` in `Persistent` storage).
- **Pre-Mutation Accumulator Update:** On the first swap/liquidity update of a ledger (`dt = now - last_ts > 0`), `cum_price += prev_spot_price * dt` executes **strictly before** mutating pool reserves—making 1-ledger flash-pump TWAP manipulation impossible. During the first `30 minutes` post-graduation, `get_twap_30m()` enforces a cold-start guard of **`max(graduation_price, current_twap)`**.
- **Two-Leg USD-to-`STRN` Oracle Pricing:** Both **Explorer Spotlight (`$25 / day`)** and **`.xlm` `STRN` registrations** compute USD-to-`STRN` conversion via:
  $$\text{STRN/USD} = \text{Reflector}(\text{XLM/USD},\; \text{decimals}=14,\; \text{max\_staleness}=900\text{s},\; \text{price} > 0) \times \text{SaturnAMM.get\_twap\_30m}(\text{STRN/XLM})$$

---

## 7. Complete Ecosystem Fee & Discount Schedule

### 7.1 Master Fee Schedule

| Module & Action | Fee | Settlement & Audit-Hardened Routing |
| :--- | :--- | :--- |
| **Global `FeeRouter` XLM Split** | — | **`80%` Saturn Foundation (XLM)** \| **`20%` Queued `buyback_xlm_buffer`** -> TWAP-guarded `flush_buyback()` (`<= 0.50%` reserve, `>= 10m`, `<= 2%` TWAP slip) -> **`BlackHole`** |
| **Global `FeeRouter` `STRN` Split** | — | **`50%` Saturn Foundation (`STRN`)** \| **`50%` `STRN` `StakingPool`** |
| **Token Launch Creation** | **`50 XLM`** | `100%` -> `FeeRouter` *(`0 XLM` for `STRN` genesis; includes `<= 2 MB` staged-then-pinned Arweave icon/metadata)* |
| **Bonding Curve Buy / Sell** | **`1.00%` (`100 bps`)** | `50 bps` `FeeRouter` \| `30 bps` Creator (`claimable_xlm` pull vault) \| `20 bps` XLM buffer -> **Post-Grad TWAP-Dripped Queue** (`<= 0.50%` reserve, `>= 15m`, `spot <= twap_30m * 1.02`) -> **`BlackHole`** |
| **Bonding Curve Graduation (`30k XLM` net)** | **`2.00%` (`600 XLM`)** | `400 XLM` `FeeRouter` \| `200 XLM` Creator (`claimable_xlm` pull vault) *(`0%` on `STRN`; partial-fills crossing buy & refunds excess)* |
| **`SaturnAMM` Launchpad Pool Swap** | **`0.30%–1.00%`** (`FEE_DENOM = 10_000_000`) | `50%` Pool LPs \| `12.5%` Token `StakingPool` (SEP-41 push) \| `12.5%` Token `BlackHole` \| `12.5%` Creator (`claimable_xlm`) \| `12.5%` `FeeRouter` |
| **`SaturnAMM` Non-Launchpad Swap** | **`0.30%` fixed** | `25 bps` Pool LPs \| `5 bps` `FeeRouter` |
| **NFT Collection Deploy (SEP-50)** | **`50 XLM`** *(+ overage)* | `100%` -> `FeeRouter`; staged `24h` -> pinned to Arweave post-tx confirmation; includes **`<= 25 MB` aggregate storage** (per-MB XLM overages via Reflector `XLM/USD`) |
| **NFT Primary Launchpad Mint** | **`2.50%`** *(min `0.50 XLM`)* | If `mint_price >= 20 XLM`: deducted from `mint_price` (`creator` -> `claimable_xlm`). If `mint_price < 20 XLM` (incl. **`0 XLM` Free Mints**): **additive** `0.50 XLM` protocol fee (minus holder discount) paid on top by minter; `100%` of `mint_price` -> Creator `claimable_xlm` |
| **NFT & `.xlm` Secondary Sale** | **`2.00%`** + `0–10%` Royalty | `2.00%` -> `FeeRouter` \| `0–10%` Royalty accrued to Creator `claimable_xlm`; `BidEscrow` enforces `min_net_seller_xlm` & `try_transfer` -> `claimable_xlm[bidder]` refund fallback |
| **Custom SEP-41 Token Creator** | **`75 XLM`** | `100%` -> `FeeRouter` |
| **Classic-to-SEP-41 Native SAC Deployer** | **`0 XLM` (Free)** | Native Soroban `deploy_stellar_asset_contract_v2` (`FromAsset`) — zero bridge risk |
| **Token & LP Locker (`TokenLocker`)** | **`25 XLM` / lock** | `100%` -> `FeeRouter` *(non-upgradable `TokenLocker`; Launchpad graduation LP lock = `0 XLM`)* |
| **Airdrop Hub** *(Multisend / Inbox)* | **`0.05 XLM` / recipient** | `100%` -> `FeeRouter` *(`20 XLM` min; `100 XLM` max cap on Merkle Inbox drops; enforces `claims <= paid_recipient_cap` unless `100 XLM` paid + optional `clawback_after >= created_at + 90d`)* |
| **Trustline Reclaimer** | **`10%` of reclaimed XLM** | `0.05 XLM` per `0.50 XLM` trustline (`25 XLM` max/batch); atomic Classic `<= 90 × ChangeTrustOp + 1 × PaymentOp(G_COLLECTOR)` -> swept to `FeeRouter` |
| **Account Merger** | **`2 XLM` flat** *(capped)* | Atomic Classic `1 × PaymentOp(G_COLLECTOR) + 1 × AccountMergeOp` -> swept to `FeeRouter`. If merged balance `< 2.5 XLM`, capped at **`min(2.0 XLM, 10% of merged XLM)`** (or destination-sponsored) |
| **Explorer Spotlight (24h Featured)** | **`$25 / day` in `STRN`** | Priced via `Reflector(XLM/USD, <= 900s, price > 0) * SaturnAMM.get_twap_30m(STRN/XLM)` -> `FeeRouter` (`50%` Foundation / `50%` `STRN` Staking) |
| **`SaturnDAO` Proposal Deposit** | **`250 STRN` refundable** | Requires `>= 10,000 SP` (`>= 72h` lot age). Refunded iff **`for_sp >= min(5% of snapshot_total_sp, 50,000 SP) || for_sp > against_sp`**; else sent to `STRN` `StakingPool` |

### 7.2 `.xlm` Domain Pricing, RFC-1123 Validation & Expiry Lifecycle

- **Annual Base USD Tiers** *(converted via `Reflector(XLM/USD, decimals=14, max_staleness=900s, price > 0)` + `SaturnAMM.get_twap_30m(STRN/XLM)`)*:
  - **3 chars:** `$80 / yr` | **4 chars:** `$40 / yr` | **5 chars:** `$20 / yr` | **6–32 chars:** `$10 / yr` *(1–2 char & system names reserved)*.
- **Multi-Year Discounts:** `1yr: 0%` | `2yr: 5%` | `3yr: 10%` | `4yr: 12.5%` | `5yr: 15%` | `6–9yr: 20%` | **`10yr: 25%`**.
- **Pay in `STRN` Discount:** Additional **`20%` multiplicative discount** (up to **`40%` total savings** on a 10-year registration).
- **Strict RFC-1123 & Anti-Punycode Validation:** Raw ASCII `3..=32` bytes strictly in `[a-z0-9-]`, forbidding leading or trailing `-` (`bytes[0] != b'-'`, `bytes[len - 1] != b'-'`) and forbidding `bytes[2..4] == b"--"` (blocking `xn--` IDNA Punycode homoglyph phishing). `DomainRecord` resolver payloads are capped at **`<= 512 bytes`**.
- **`registration_epoch`, Expiry Transfer Lock & Live Reverse Resolution:**
  - Every domain tracks **`registration_epoch: u64`**, incrementing on post-30-day-grace re-registration and clearing prior SEP-50 approvals/records so stale `Marketplace` listings and `BidEscrow` offers (which store `expected_epoch`) are automatically invalidated.
  - `XLMRegistry.transfer()` reverts whenever `now >= expires_at` (during the 30-day grace period, only `renew()` is permitted), and `Marketplace` listings / `BidEscrow` acceptances require **`expires_at >= now + 7 days`**.
  - Both `resolve_reverse(addr)` and the `+5%` `.xlm` fee discount perform **live bidirectional validation**: `Domain(ReverseRecord(addr)).owner == addr && now < expires_at`.

### 7.3 Holder Fee Discount Tiers (`STRN` `SP` + `.xlm` Primary Identity)

Applies to Creation fees, NFT Mint/Market protocol fees, Tools fees, and `FeeRouter`'s XLM stroop share of Curve/Swap fees *(never reducing Pool LP fees, `StakingPool` shares, `BlackHole` shares, or Creator royalties; skipped for internal protocol contract callers `StakingPool`, `FeeRouter`, and `LaunchpadFactory`)*:
- **Eligibility Guard:** `STRN` `SP` tiers count only `StakeLot`s aged **`>= 72 hours` (`259,200s`)**; the `.xlm` bonus requires live bidirectional ownership & non-expiry (`now < expires_at`).
- **Active `.xlm` Primary Domain:** **`+5%` off** *(stackable)*
- **Orbit (`>= 1,000 SP`):** **`10%` off** (`15%` with `.xlm`)
- **Ring (`>= 10,000 SP`):** **`20%` off** (`25%` with `.xlm`)
- **Titan (`>= 50,000 SP`):** **`30%` off** (**`35%` max** with `.xlm`)

---

## 8. Feature Integrity, Immutability, Governance & Soroban Security Invariants

1. **URI-Verified Creator Immutability & Secondary Market Protection:**
   - **Launchpad Tokens (`Make Immutable`) & SEP-50 Collections (`lock_collection()`):** Both entrypoints verify on-chain that the metadata / `base_uri` starts with **`ar://` or `ipfs://`** (rejecting mutable `http://`/`https://` servers) before permanently revoking mutability and awarding **`Immutable Metadata`** / **`Immutable Collection`** badges.
   - **Mint-Only Pause & Royalty Front-Run Protection:** Collection `paused: bool` applies **strictly to primary `mint()`**, never SEP-50 `transfer()`. `BidEscrow.accept_bid()` enforces a seller-signed **`min_net_seller_xlm`** floor to defeat pre-lock royalty-hike front-running.
2. **Non-Upgradable Vaults (`BlackHole`, `TokenLocker`) & `48h–72h` Timelocked `Governance`:**
   - Neither `BlackHole` nor `TokenLocker` contains an `upgrade()` entrypoint—graduated LP locks and Black-Holed tokens are **cryptographically permanent**.
   - All upgradable contracts route upgrades, oracle updates, and parameter changes through **`Governance`'s `48h–72h` on-chain Timelock** (with diagnostic events), **Hardcoded Fee Ceilings**, and **Two-Step Admin Transfer (`propose_admin` -> `accept_admin`)**.
3. **Acyclic Call Graph & TWAP-Guarded Buyback Queues:**
   - `FeeRouter.route_xlm()` always queues its `20%` XLM share (never calling `SaturnAMM` mid-swap); `SaturnAMM.swap()` pushes SEP-41 tokens without invoking `StakingPool`; `StakingPool.fund_rewards_xlm()` lets `sync_pool()` sweep `bought_tokens + fee_tok` once.
   - Both **`FeeRouter.flush_buyback()`** (`<= 0.50%` XLM reserve, `>= 10m` interval, `min_strn_out >= expected_from_30m_twap * 0.98`) and the **Post-Graduation `0.20%` Buyback Queue** (`<= 0.50%` XLM reserve, `>= 15m` interval, `spot <= twap_30m * 1.02`) block atomic sibling-call sandwich extraction.
4. **Pull-Based Creator XLM Vault & Safe Refund Fallback:**
   - All Creator XLM payouts (Curve `30 bps`, Grad `200 XLM`, `SaturnAMM` `12.5%` XLM, NFT `0–10%` Royalties) accrue into pull-claimable **`claimable_xlm[creator]`**, and `BidEscrow` outbid refunds use **`try_transfer`** with fallback to `claimable_xlm[bidder]`—eliminating permanent swap/auction DoS from deleted Classic `G...` accounts.
5. **Soroban `64 KiB` Entry Bounds, Archival TTLs & Classic `G_COLLECTOR` Separation:**
   - `StakeLot`s compact into `14-day` epochs (`<= 53` entries, `< 4 KiB`), `pending_power_downs` cap at `<= 8` entries (or single rolling slot), `.xlm` `DomainRecord`s cap at `<= 512 bytes`, and all `SaturnDAO` votes, DEX pools, listings, and bids live in individual `Persistent` `DataKey`s (zero unbounded inline `Vec`/`Map`).
   - All balances, locks, `.xlm` records, `StakeLot`s, and DAO proposals live in `Persistent` storage with auto-TTL bumps on `BlackHole` and `StakingPool` token transfers, Keeper background renewals, and 2-tx **`RestoreFootprintOp` -> `InvokeHostFunctionOp`** frontend handling.
   - Direct multisends auto-chunk into ~25-recipient Soroban batches; Classic Trustline Reclaimer (`<= 90` ops) and Account Merger route fees atomically to Classic **`G_COLLECTOR`** before sweeping via SAC to `FeeRouter`.
6. **Admin UI Code-Splitting & Cryptographic SEP-10 Backend Auth:**
   - The Foundation Admin UI is dynamically code-split from the main bundle, and all off-chain admin APIs enforce cryptographic **SEP-10 / Ed25519 signature verification** against `Governance.get_admin()`.

---

## 9. Phased Implementation Roadmap

1. **Phase 1 — Hardened Core Soroban Contracts (Testnet):** `Governance` (`48h–72h` timelock, fee ceilings, 2-step admin), immutable `BlackHole` & non-upgradable `TokenLocker`, `FeeRouter` (always-queued `20%` XLM + TWAP-guarded `flush_buyback`), `SaturnAMM` (`FEE_DENOM = 10_000_000`, plain SEP-41 push, pull `claimable_xlm`, `16`-slot TWAP ring-buffer, dynamic `0.30%–1.00%` fee hook), `StakingPool` (`12%/yr` Padé `(2,2)` decay + `10^12` `3.33%/day` fast drip + `MIN_EFFECTIVE_SP` + `14-day` epoch lots + Dual-Accumulator `I_0`/`I_1` + `72h` warmup + LIFO Power Down), and `LaunchpadFactory` (ceiling-safe `x0`/`y0`, partial-fill net `X_target`, dust sweep, 20-wk vesting, Post-Grad TWAP-Dripped Buyback Queue).
2. **Phase 2 — Web App Shell, Launchpad, Explorer & Staking UI:** `70px` header/sidebar, starfield + gravity cursor, Stellar Wallets Kit with 2-tx `RestoreFootprintOp` UX, `STRN` #1 launch, Token Explorer (with live `BlackHole` counter & Reflector+TWAP Spotlight), `SaturnAMM` Swap/LP UI, Staking/LIFO Power-Down UI, Pull-Based Creator XLM Claim Center, Two-Stage Paid Arweave uploader, and code-split SEP-10-authenticated **Foundation Admin Panel**.
3. **Phase 3 — `.xlm` Registry, `SaturnDAO` & Stellar Tools:** `XLMRegistry` (Reflector `XLM/USD` + `STRN` TWAP, RFC-1123/anti-Punycode, `registration_epoch`, `<= 512B` records, live bidirectional reverse checks), `SaturnDAO` (snapshot & vote-lock, `DataKey::Vote`), Domain Manager, Custom SEP-41 Creator, Native SAC Deployer (`FromAsset`), `AirdropHub` (Merkle cap + `90d+` clawback), and Classic `G_COLLECTOR`-routed Trustline Reclaimer & Account Merger.
4. **Phase 4 — SEP-50 NFT Suite, Unified Marketplace & Mainnet Audit:** `NFTFactory` (`ar://`/`ipfs://`-verified `lock_collection()`, additive `0.50 XLM` `< 20 XLM` / Free Mint floor, mint-only pause, `25 MB` Arweave quota), unified NFT + `.xlm` `Marketplace` & `BidEscrow` (`min_net_seller_xlm`, `try_transfer` refund fallback, `expected_epoch` + `7d` expiry check), end-to-end invariant fuzzing, and Mainnet launch.
