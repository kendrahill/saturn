import fs from "node:fs";
import { Keypair } from "@stellar/stellar-sdk";
import { SaturnSorobanClient } from "../packages/sdk/dist/index.js";

const base = process.env.SATURN_WEB_URL || "https://saturn-web.pages.dev";
const manifest = JSON.parse(fs.readFileSync("deployments/testnet.json", "utf8"));
const envLines = fs.readFileSync(".env.testnet.local", "utf8").trim().split(/\r?\n/);
const secret = envLines.find((l) => l.startsWith("SATURN_DEPLOYER_SECRET="))!.split("=")[1];
const kp = Keypair.fromSecret(secret);

// 1. Live Stellar Testnet Soroban RPC verification
const client = new SaturnSorobanClient("testnet");
const [govAdmin, feeRouterBuf, strnSupply] = await Promise.all([
  client.readContract<string>(manifest.addresses.governance, "get_admin"),
  client.readContract<bigint>(manifest.addresses.feeRouter, "get_buyback_buffer"),
  client.readContract<bigint>(manifest.addresses.strnToken, "total_supply"),
]);
console.log("0) Testnet Soroban RPC ->", {
  govAdmin,
  feeRouterBuybackBufferStroops: String(feeRouterBuf),
  strnTotalSupply: String(strnSupply),
});

// 2. Live D1 /api/tokens check
const tokRes = await fetch(`${base}/api/tokens`);
console.log("1) GET /api/tokens ->", tokRes.status, await tokRes.text());

// 3. Live Cryptographic SEP-10 / Ed25519 Admin round-trip
const chRes = await fetch(`${base}/api/admin/challenge?account=${kp.publicKey()}`);
const chJson = (await chRes.json()) as { challenge: string; hmac: string };
const sigB64 = Buffer.from(kp.sign(Buffer.from(chJson.challenge, "utf8"))).toString("base64");
const statusRes = await fetch(`${base}/api/admin/status`, {
  headers: {
    "X-Saturn-Admin-Account": kp.publicKey(),
    "X-Saturn-Admin-Challenge": chJson.challenge,
    "X-Saturn-Admin-Hmac": chJson.hmac,
    "X-Saturn-Admin-Signature": sigB64,
  },
});
console.log("2) SEP-10 Ed25519 GET /api/admin/status ->", statusRes.status, await statusRes.text());

// 4. Live Two-Stage Media Pipeline verified against real confirmed Stellar Testnet TX
const fd = new FormData();
fd.append("kind", "token");
fd.append("file", new Blob(["saturn-strn-icon-v2"], { type: "image/svg+xml" }), "strn.svg");
const stageRes = await fetch(`${base}/api/media/stage`, { method: "POST", body: fd });
const stageJson = (await stageRes.json()) as { sha256: string };
console.log("3a) POST /api/media/stage ->", stageRes.status, JSON.stringify(stageJson));

const commitRes = await fetch(`${base}/api/media/commit`, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify({
    sha256: stageJson.sha256,
    txHash: "2b9b1566d50e846e70d81861cc503a27bb87811a9b05657ff6711a3fb13fb474",
    kind: "token",
    expectedPayer: kp.publicKey(),
  }),
});
console.log("3b) POST /api/media/commit ->", commitRes.status, await commitRes.text());
