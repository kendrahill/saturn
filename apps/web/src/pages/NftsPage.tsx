import { useState } from "react";
import { Gavel, Image as ImageIcon, Lock, Plus, ShieldCheck, Tag, Upload, X } from "lucide-react";
import { MAX_NFT_BASE_BUNDLE_BYTES } from "@saturn/sdk";
import { useSaturn } from "../context/SaturnContext";

interface NftCollectionItem {
  id: number;
  name: string;
  symbol: string;
  baseUri: string;
  minted: number;
  maxSupply: number;
  mintPriceXlm: number;
  royaltyBps: number;
  isLocked: boolean;
  mintPaused: boolean;
}

interface MarketListingItem {
  id: number;
  kind: "nft" | "xlm-domain";
  title: string;
  subtitle: string;
  priceXlm: number;
  royaltyBps: number;
  epoch?: number;
  immutableBadge: boolean;
}

export function NftsPage() {
  const { holderDiscountPct, runSimulatedTwoStepTx } = useSaturn();
  const [tab, setTab] = useState<"marketplace" | "launchpad">("marketplace");
  const [createOpen, setCreateOpen] = useState(false);

  const [colName, setColName] = useState("");
  const [colSymbol, setColSymbol] = useState("");
  const [colMaxSupply, setColMaxSupply] = useState("1000");
  const [colMintPrice, setColMintPrice] = useState("0");
  const [colRoyaltyPct, setColRoyaltyPct] = useState("5");
  const [bundleInfo, setBundleInfo] = useState<{
    name: string;
    sizeMb: number;
    overageMb: number;
    sha256: string;
  } | null>(null);

  const [collections, setCollections] = useState<NftCollectionItem[]>([
    {
      id: 1,
      name: "Saturn Genesis Rings",
      symbol: "RING",
      baseUri: "ar://saturn-genesis-rings-bundle/",
      minted: 412,
      maxSupply: 1000,
      mintPriceXlm: 0, // 0 XLM Free Mint -> additive 0.50 XLM floor!
      royaltyBps: 500,
      isLocked: true,
      mintPaused: false,
    },
    {
      id: 2,
      name: "Soroban Cosmonauts",
      symbol: "COSMO",
      baseUri: "ipfs://QmSorobanCosmonautsV2/",
      minted: 185,
      maxSupply: 500,
      mintPriceXlm: 45,
      royaltyBps: 750,
      isLocked: true,
      mintPaused: false,
    },
  ]);

  const [listings, setListings] = useState<MarketListingItem[]>([
    {
      id: 101,
      kind: "nft",
      title: "Saturn Genesis Ring #042",
      subtitle: "SEP-50 • ar:// Immutable Collection",
      priceXlm: 185,
      royaltyBps: 500,
      immutableBadge: true,
    },
    {
      id: 102,
      kind: "xlm-domain",
      title: "stellar.xlm",
      subtitle: "SEP-50 .xlm Domain • Epoch #1 • Expires > 7d Verified",
      priceXlm: 640,
      royaltyBps: 0,
      epoch: 1,
      immutableBadge: true,
    },
    {
      id: 103,
      kind: "nft",
      title: "Soroban Cosmonaut #108",
      subtitle: "SEP-50 • ipfs:// Immutable Collection",
      priceXlm: 92,
      royaltyBps: 750,
      immutableBadge: true,
    },
  ]);

  const handleStageBundle = async (file: File) => {
    const sizeMb = file.size / (1024 * 1024);
    const overageBytes = Math.max(0, file.size - MAX_NFT_BASE_BUNDLE_BYTES);
    const overageMb = overageBytes > 0 ? Math.ceil(overageBytes / (1024 * 1024)) : 0;

    const buf = await file.arrayBuffer();
    const digest = await crypto.subtle.digest("SHA-256", buf);
    const sha256 = Array.from(new Uint8Array(digest))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
    setBundleInfo({ name: file.name, sizeMb, overageMb, sha256 });
  };

  const deployBaseFee = (50 * (100 - holderDiscountPct)) / 100;

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <div className="flex items-center gap-2 text-xs font-medium text-[#00d4a8]">
            <ImageIcon className="h-3.5 w-3.5" />
            <span>SEP-50 NFT Launchpad &amp; Unified NFT / .xlm BidEscrow Marketplace</span>
          </div>
          <h1 className="font-display mt-1 text-2xl font-bold text-white">NFTs &amp; Marketplace</h1>
        </div>
        <div className="flex items-center gap-2.5">
          <div className="flex rounded-xl border border-white/[0.08] bg-[#0b0f17] p-1 text-xs">
            <button
              onClick={() => setTab("marketplace")}
              className={`rounded-lg px-3.5 py-1.5 font-semibold transition ${
                tab === "marketplace" ? "bg-[#00d4a8] text-[#04110d]" : "text-slate-400"
              }`}
            >
              Unified Market
            </button>
            <button
              onClick={() => setTab("launchpad")}
              className={`rounded-lg px-3.5 py-1.5 font-semibold transition ${
                tab === "launchpad" ? "bg-[#00d4a8] text-[#04110d]" : "text-slate-400"
              }`}
            >
              Mint Launchpad
            </button>
          </div>
          <button
            onClick={() => setCreateOpen(true)}
            className="saturn-cta flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs"
          >
            <Plus className="h-4 w-4" />
            <span>Create Collection</span>
          </button>
        </div>
      </div>

      {tab === "marketplace" ? (
        <div className="grid grid-cols-1 gap-4 md:grid-cols-3">
          {listings.map((item) => {
            const netSellerFloor = item.priceXlm * (1 - 0.02 - item.royaltyBps / 10_000);
            return (
              <div key={item.id} className="glass-card glass-card-hover flex flex-col justify-between rounded-2xl p-5">
                <div>
                  <div className="flex h-36 items-center justify-center rounded-xl bg-gradient-to-br from-[#00d4a8]/15 via-[#0b0f17] to-[#06080d] ring-1 ring-white/[0.08]">
                    <div className="text-center">
                      <div className="font-display text-lg font-bold text-white">{item.title}</div>
                      <div className="mt-1 text-[10px] text-[#00d4a8]">
                        {item.kind === "xlm-domain" ? ".XLM DOMAIN NFT" : "SEP-50 COLLECTIBLE"}
                      </div>
                    </div>
                  </div>
                  <div className="mt-3 flex flex-wrap items-center gap-1.5 text-[10px]">
                    {item.immutableBadge && (
                      <span className="inline-flex items-center gap-1 rounded bg-[#00d4a8]/15 px-2 py-0.5 font-medium text-[#00d4a8]">
                        <ShieldCheck className="h-3 w-3" /> Verified
                      </span>
                    )}
                    <span className="rounded bg-white/[0.06] px-2 py-0.5 text-slate-300">
                      2.0% Market + {(item.royaltyBps / 100).toFixed(1)}% Royalty
                    </span>
                  </div>
                  <div className="mt-2 text-xs text-slate-400">{item.subtitle}</div>
                </div>

                <div className="mt-4 space-y-2 border-t border-white/[0.08] pt-3">
                  <div className="flex items-center justify-between">
                    <span className="text-xs text-slate-400">List Price</span>
                    <span className="font-mono-tabular text-base font-bold text-white">
                      {item.priceXlm} XLM
                    </span>
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <button
                      onClick={() =>
                        runSimulatedTwoStepTx(`Marketplace.buy_listing(#${item.id})`, undefined, () => {
                          setListings((prev) => prev.filter((l) => l.id !== item.id));
                        })
                      }
                      className="saturn-cta flex items-center justify-center gap-1 rounded-xl py-2 text-xs"
                    >
                      <Tag className="h-3.5 w-3.5" /> Buy Now
                    </button>
                    <button
                      onClick={() =>
                        runSimulatedTwoStepTx(
                          `BidEscrow.place_bid(#${item.id}, min_net=${netSellerFloor.toFixed(1)} XLM)`,
                        )
                      }
                      className="flex items-center justify-center gap-1 rounded-xl border border-white/15 bg-white/[0.04] py-2 text-xs font-semibold text-slate-200 hover:border-[#00d4a8]/40 hover:text-[#00d4a8]"
                    >
                      <Gavel className="h-3.5 w-3.5" /> Place Bid
                    </button>
                  </div>
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-5 md:grid-cols-2">
          {collections.map((col) => {
            const isFreeOrLow = col.mintPriceXlm < 20;
            const additiveFee = (0.5 * (100 - holderDiscountPct)) / 100;
            const totalMintPay = isFreeOrLow ? col.mintPriceXlm + additiveFee : col.mintPriceXlm;
            return (
              <div key={col.id} className="glass-card space-y-3 rounded-2xl p-5">
                <div className="flex items-start justify-between">
                  <div>
                    <div className="flex items-center gap-2">
                      <h2 className="font-display text-base font-bold text-white">{col.name}</h2>
                      <span className="font-mono-tabular text-xs text-slate-400">${col.symbol}</span>
                    </div>
                    <div className="font-mono-tabular mt-1 text-[11px] text-[#00d4a8]">
                      {col.baseUri}
                    </div>
                  </div>
                  {col.isLocked && (
                    <span className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-2 py-0.5 text-[10px] font-semibold text-emerald-300">
                      <Lock className="h-3 w-3" /> Immutable Collection
                    </span>
                  )}
                </div>

                <div className="grid grid-cols-3 gap-2 rounded-xl bg-[#06080d]/85 p-3 font-mono-tabular text-[11px]">
                  <div>
                    <div className="text-slate-500">Minted</div>
                    <div className="text-white">
                      {col.minted} / {col.maxSupply}
                    </div>
                  </div>
                  <div>
                    <div className="text-slate-500">Mint Price</div>
                    <div className="text-[#00d4a8]">
                      {col.mintPriceXlm === 0 ? "FREE (0 XLM)" : `${col.mintPriceXlm} XLM`}
                    </div>
                  </div>
                  <div>
                    <div className="text-slate-500">Royalty</div>
                    <div className="text-white">{(col.royaltyBps / 100).toFixed(1)}%</div>
                  </div>
                </div>

                <div className="text-[11px] text-slate-400">
                  {isFreeOrLow
                    ? `Additive ${additiveFee.toFixed(2)} XLM protocol fee floor paid on top (100% of mint price -> Creator pull vault).`
                    : `2.50% protocol fee deducted from mint price; creator proceeds -> claimable_xlm.`}
                </div>

                <button
                  onClick={() =>
                    runSimulatedTwoStepTx(
                      `NFTFactory.mint(${col.symbol}, total=${totalMintPay.toFixed(2)} XLM)`,
                      undefined,
                      () => {
                        setCollections((prev) =>
                          prev.map((c) => (c.id === col.id ? { ...c, minted: c.minted + 1 } : c)),
                        );
                      },
                    )
                  }
                  className="saturn-cta w-full rounded-xl py-2.5 text-xs"
                >
                  Mint {col.symbol} ({totalMintPay.toFixed(2)} XLM Total)
                </button>
              </div>
            );
          })}
        </div>
      )}

      {/* No-Code SEP-50 Collection Creator Modal */}
      {createOpen && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
          <div className="glass-card w-full max-w-lg space-y-4 rounded-2xl p-6 shadow-2xl">
            <div className="flex items-center justify-between">
              <div>
                <h2 className="font-display text-lg font-bold text-white">
                  Deploy No-Code SEP-50 Collection
                </h2>
                <p className="text-xs text-slate-400">
                  50 XLM includes &lt;= 25 MB R2-&gt;Arweave bundle storage (Reflector XLM/USD overage above 25 MB)
                </p>
              </div>
              <button
                onClick={() => setCreateOpen(false)}
                className="rounded-lg p-1.5 text-slate-400 hover:bg-white/10 hover:text-white"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <input
                value={colName}
                onChange={(e) => setColName(e.target.value)}
                placeholder="Collection Name"
                className="rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white"
              />
              <input
                value={colSymbol}
                onChange={(e) => setColSymbol(e.target.value.toUpperCase())}
                placeholder="SYMBOL"
                className="font-mono-tabular rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-xs text-white"
              />
            </div>

            <div className="grid grid-cols-3 gap-3 text-xs">
              <div>
                <label className="text-[11px] text-slate-400">Max Supply</label>
                <input
                  value={colMaxSupply}
                  onChange={(e) => setColMaxSupply(e.target.value)}
                  className="font-mono-tabular mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-white"
                />
              </div>
              <div>
                <label className="text-[11px] text-slate-400">Mint Price (XLM)</label>
                <input
                  value={colMintPrice}
                  onChange={(e) => setColMintPrice(e.target.value)}
                  className="font-mono-tabular mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-white"
                />
              </div>
              <div>
                <label className="text-[11px] text-slate-400">Royalty (0–10%)</label>
                <input
                  value={colRoyaltyPct}
                  onChange={(e) => setColRoyaltyPct(e.target.value)}
                  className="font-mono-tabular mt-1 w-full rounded-xl border border-white/[0.1] bg-[#06080d] px-3 py-2 text-white"
                />
              </div>
            </div>

            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-dashed border-white/15 bg-[#06080d]/80 px-4 py-3 text-xs hover:border-[#00d4a8]/50">
              <span className="flex items-center gap-2 text-slate-300">
                <Upload className="h-4 w-4 text-[#00d4a8]" />
                {bundleInfo
                  ? `${bundleInfo.name} (${bundleInfo.sizeMb.toFixed(2)} MB • ${bundleInfo.overageMb} MB overage)`
                  : "Stage Collection ZIP/Media Bundle to R2 (<= 25 MB included)"}
              </span>
              <input
                type="file"
                className="hidden"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) handleStageBundle(f);
                }}
              />
            </label>

            <button
              disabled={!colName.trim() || !colSymbol.trim()}
              onClick={async () => {
                await runSimulatedTwoStepTx(
                  `NFTFactory.create_collection(${colSymbol}, ${deployBaseFee.toFixed(2)} XLM)`,
                  undefined,
                  () => {
                    setCollections((prev) => [
                      {
                        id: prev.length + 1,
                        name: colName.trim(),
                        symbol: colSymbol.trim().toUpperCase(),
                        baseUri: `ar://saturn_${(bundleInfo?.sha256 || "manifest").slice(0, 20)}/`,
                        minted: 0,
                        maxSupply: Number(colMaxSupply) || 100,
                        mintPriceXlm: Number(colMintPrice) || 0,
                        royaltyBps: Math.min(1000, Math.max(0, Math.round((Number(colRoyaltyPct) || 0) * 100))),
                        isLocked: true,
                        mintPaused: false,
                      },
                      ...prev,
                    ]);
                  },
                );
                setCreateOpen(false);
                setColName("");
                setColSymbol("");
              }}
              className="saturn-cta w-full rounded-xl py-3 text-xs"
            >
              Deploy Collection ({deployBaseFee.toFixed(2)} XLM) &amp; Pin to Arweave
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
