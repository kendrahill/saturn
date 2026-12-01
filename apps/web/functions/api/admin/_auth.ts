import {
  BASE_FEE,
  Contract,
  Keypair,
  rpc,
  scValToNative,
  TransactionBuilder,
} from "@stellar/stellar-sdk";
import type { SaturnPagesEnv } from "../_types";

const CHALLENGE_TTL_SECS = 300; // 5 minutes

/**
 * Statelessly queries on-chain `Governance.get_admin()` directly from Soroban RPC.
 */
export async function fetchOnChainGovernanceAdmin(env: SaturnPagesEnv): Promise<string | null> {
  const govId = env.GOVERNANCE_CONTRACT_ID;
  if (!govId) return null;
  const rpcUrl = env.SOROBAN_RPC_URL || "https://soroban-testnet.stellar.org";
  const passphrase =
    env.STELLAR_NETWORK === "mainnet"
      ? "Public Global Stellar Network ; September 2015"
      : "Test SDF Network ; September 2015";

  const server = new rpc.Server(rpcUrl);
  const dummyAccount = {
    accountId: () => "GAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAWHF",
    sequenceNumber: () => "0",
    incrementSequenceNumber: () => {},
  };
  const contract = new Contract(govId);
  const tx = new TransactionBuilder(dummyAccount as never, {
    fee: BASE_FEE,
    networkPassphrase: passphrase,
  })
    .addOperation(contract.call("get_admin"))
    .setTimeout(30)
    .build();

  const sim = await server.simulateTransaction(tx);
  if (rpc.Api.isSimulationError(sim) || !("result" in sim) || !sim.result) {
    return null;
  }
  const admin = scValToNative(sim.result.retval);
  return typeof admin === "string" ? admin : null;
}

async function signHmac(secret: string, message: string): Promise<string> {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    enc.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, enc.encode(message));
  return Array.from(new Uint8Array(sig))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}

/**
 * Generates a stateless HMAC-bound SEP-10 / Ed25519 challenge string for `account`.
 */
export async function issueAdminChallenge(env: SaturnPagesEnv, account: string): Promise<{
  challenge: string;
  expiresAt: number;
  hmac: string;
}> {
  const secret = env.ADMIN_CHALLENGE_SECRET || "saturn-testnet-ephemeral-hmac-secret";
  const nonceBytes = new Uint8Array(16);
  crypto.getRandomValues(nonceBytes);
  const nonce = Array.from(nonceBytes)
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  const expiresAt = Math.floor(Date.now() / 1000) + CHALLENGE_TTL_SECS;
  const challenge = `saturn:admin:sep10:${account}:${nonce}:${expiresAt}`;
  const hmac = await signHmac(secret, challenge);
  return { challenge, expiresAt, hmac };
}

/**
 * Cryptographically verifies:
 * 1. Challenge HMAC integrity & non-expiry (`now <= expiresAt`).
 * 2. Ed25519 signature over `challenge` by Stellar `G...` `account`.
 * 3. Live on-chain `Governance.get_admin() === account` via Soroban RPC.
 */
export async function verifyAdminRequest(
  request: Request,
  env: SaturnPagesEnv,
): Promise<{ ok: true; admin: string } | { ok: false; status: number; error: string }> {
  const account = request.headers.get("X-Saturn-Admin-Account")?.trim() || "";
  const challenge = request.headers.get("X-Saturn-Admin-Challenge")?.trim() || "";
  const hmac = request.headers.get("X-Saturn-Admin-Hmac")?.trim() || "";
  const signatureB64 = request.headers.get("X-Saturn-Admin-Signature")?.trim() || "";

  if (!account || !challenge || !hmac || !signatureB64) {
    return { ok: false, status: 401, error: "Missing SEP-10 / Ed25519 admin authentication headers" };
  }

  // 1. Verify HMAC and challenge format/expiry
  const secret = env.ADMIN_CHALLENGE_SECRET || "saturn-testnet-ephemeral-hmac-secret";
  const expectedHmac = await signHmac(secret, challenge);
  if (expectedHmac !== hmac) {
    return { ok: false, status: 401, error: "Invalid admin challenge HMAC" };
  }

  const parts = challenge.split(":");
  if (parts.length !== 6 || parts[0] !== "saturn" || parts[1] !== "admin" || parts[3] !== account) {
    return { ok: false, status: 401, error: "Malformed admin challenge payload" };
  }
  const expiresAt = Number(parts[5]);
  if (!Number.isFinite(expiresAt) || Math.floor(Date.now() / 1000) > expiresAt) {
    return { ok: false, status: 401, error: "Admin challenge expired" };
  }

  // 2. Cryptographic Ed25519 signature verification via @stellar/stellar-sdk Keypair.verify
  try {
    const kp = Keypair.fromPublicKey(account);
    const sigBytes = Uint8Array.from(atob(signatureB64), (c) => c.charCodeAt(0));
    const msgBytes = new TextEncoder().encode(challenge);
    const valid = kp.verify(msgBytes as unknown as never, sigBytes as unknown as never);
    if (!valid) {
      return { ok: false, status: 403, error: "Invalid Ed25519 admin signature" };
    }
  } catch (err) {
    return {
      ok: false,
      status: 401,
      error: `Malformed Stellar public key or signature: ${err instanceof Error ? err.message : String(err)}`,
    };
  }

  // 3. Live on-chain `Governance.get_admin()` verification
  const onChainAdmin = await fetchOnChainGovernanceAdmin(env);
  if (!onChainAdmin) {
    return { ok: false, status: 503, error: "GOVERNANCE_CONTRACT_ID not configured or unreachable" };
  }
  if (onChainAdmin !== account) {
    return { ok: false, status: 403, error: "Signer does not match on-chain Governance.get_admin()" };
  }

  return { ok: true, admin: account };
}
