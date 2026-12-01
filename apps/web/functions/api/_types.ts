export interface SaturnPagesEnv {
  MEDIA_STAGING?: R2Bucket;
  SATURN_CACHE?: D1Database;
  STELLAR_NETWORK?: string;
  SOROBAN_RPC_URL?: string;
  HORIZON_URL?: string;
  GOVERNANCE_CONTRACT_ID?: string;
  LAUNCHPAD_FACTORY_ID?: string;
  NFT_FACTORY_ID?: string;
  FEE_ROUTER_ID?: string;
  G_COLLECTOR_ADDRESS?: string;
  ADMIN_CHALLENGE_SECRET?: string;
  TURBO_UPLOAD_URL?: string;
  TURBO_API_KEY?: string;
  ARWEAVE_MODE?: string;
}

export function jsonResponse(data: unknown, status = 200): Response {
  return new Response(JSON.stringify(data), {
    status,
    headers: {
      "Content-Type": "application/json; charset=utf-8",
      "Cache-Control": "no-store",
    },
  });
}

export async function sha256Hex(buffer: ArrayBuffer): Promise<string> {
  const hash = await crypto.subtle.digest("SHA-256", buffer);
  return Array.from(new Uint8Array(hash))
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
}
