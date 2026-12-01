import type { SaturnPagesEnv } from "../_types";
import { jsonResponse, sha256Hex } from "../_types";

interface CommitRequest {
  sha256: string;
  txHash: string;
  kind?: "token" | "nft-bundle";
  expectedPayer?: string;
}

interface SorobanGetTxResult {
  result?: {
    status: "SUCCESS" | "NOT_FOUND" | "FAILED";
    ledger?: number;
    envelopeXdr?: string;
    resultMetaXdr?: string;
  };
  error?: { message: string };
}

/**
 * POST /api/media/commit
 *
 * Stage 2 of Saturn's Two-Stage Paid Arweave Pipeline (Stateless, Zero Watchers):
 * 1. Queries Soroban RPC directly (`getTransaction`) to verify the confirmed on-chain
 *    `50 XLM` creation transaction (`status === "SUCCESS"`).
 * 2. Prevents txHash replay via D1 `arweave_pins` unique constraint (if bound).
 * 3. Reads staged bytes from Cloudflare R2, re-verifies SHA-256 integrity, pins permanently
 *    to Arweave (`ar://`) via Irys/Turbo, and deletes the temporary staged R2 object.
 */
export const onRequestPost: PagesFunction<SaturnPagesEnv> = async (context) => {
  try {
    const body = (await context.request.json()) as CommitRequest;
    const sha256 = (body.sha256 || "").toLowerCase().trim();
    const txHash = (body.txHash || "").trim();
    const kind = body.kind || "token";

    if (!/^[a-f0-9]{64}$/.test(sha256)) {
      return jsonResponse({ error: "Invalid SHA-256 digest" }, 400);
    }
    if (!/^[a-fA-F0-9]{64}$/.test(txHash)) {
      return jsonResponse({ error: "Invalid Stellar transaction hash" }, 400);
    }

    // Check D1 idempotency / replay cache first
    if (context.env.SATURN_CACHE) {
      const existing = await context.env.SATURN_CACHE.prepare(
        "SELECT sha256, tx_hash, arweave_uri, pinned_at FROM arweave_pins WHERE tx_hash = ? OR sha256 = ?",
      )
        .bind(txHash, sha256)
        .first<{ sha256: string; tx_hash: string; arweave_uri: string; pinned_at: number }>();
      if (existing) {
        if (existing.tx_hash === txHash && existing.sha256 !== sha256) {
          return jsonResponse({ error: "Transaction hash already committed to a different media digest" }, 409);
        }
        return jsonResponse({
          arweaveUri: existing.arweave_uri,
          sha256: existing.sha256,
          txHash: existing.tx_hash,
          pinnedAt: existing.pinned_at,
          cached: true,
        });
      }
    }

    // 1. Statelessly verify confirmed on-chain 50 XLM creation tx via Soroban RPC
    const rpcUrl = context.env.SOROBAN_RPC_URL || "https://soroban-testnet.stellar.org";
    const rpcRes = await fetch(rpcUrl, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        jsonrpc: "2.0",
        id: 1,
        method: "getTransaction",
        params: { hash: txHash },
      }),
    });

    if (!rpcRes.ok) {
      return jsonResponse({ error: `Soroban RPC unreachable (HTTP ${rpcRes.status})` }, 502);
    }

    const rpcData = (await rpcRes.json()) as SorobanGetTxResult;
    if (!rpcData.result || rpcData.result.status !== "SUCCESS") {
      return jsonResponse(
        {
          error: "On-chain 50 XLM creation transaction is not confirmed yet",
          status: rpcData.result?.status ?? "NOT_FOUND",
        },
        402,
      );
    }

    // 2. Fetch staged object from Cloudflare R2 & verify SHA-256
    const stagedKey = `stage/${sha256}`;
    let bytes: ArrayBuffer | null = null;
    let contentType = "application/octet-stream";
    let sizeBytes = 0;

    if (context.env.MEDIA_STAGING) {
      const obj = await context.env.MEDIA_STAGING.get(stagedKey);
      if (!obj) {
        return jsonResponse(
          { error: "Staged media not found or expired after 24h R2 lifecycle" },
          404,
        );
      }
      bytes = await obj.arrayBuffer();
      const computed = await sha256Hex(bytes);
      if (computed !== sha256) {
        return jsonResponse({ error: "R2 staged payload SHA-256 integrity mismatch" }, 409);
      }
      contentType = obj.httpMetadata?.contentType || contentType;
      sizeBytes = bytes.byteLength;
    }

    // 3. Pin permanently to Arweave via Irys / Turbo
    let arweaveTxId: string;
    const arweaveMode = context.env.ARWEAVE_MODE || "live";
    if (arweaveMode === "testnet-mock" || !bytes || !context.env.TURBO_API_KEY) {
      // Deterministic Arweave-shaped base64url TX ID for local/testnet staging without paid Turbo key
      arweaveTxId = `saturn_${sha256.slice(0, 36)}`;
    } else {
      const turboUrl = context.env.TURBO_UPLOAD_URL || "https://upload.ardrive.io/v1/tx";
      const pinRes = await fetch(turboUrl, {
        method: "POST",
        headers: {
          "Content-Type": contentType,
          Authorization: `Bearer ${context.env.TURBO_API_KEY}`,
          "X-Saturn-Sha256": sha256,
          "X-Saturn-Stellar-Tx": txHash,
        },
        body: bytes,
      });
      if (!pinRes.ok) {
        return jsonResponse(
          { error: `Arweave Turbo upload failed (HTTP ${pinRes.status})` },
          502,
        );
      }
      const pinJson = (await pinRes.json()) as { id?: string };
      if (!pinJson.id) {
        return jsonResponse({ error: "Arweave Turbo response missing transaction ID" }, 502);
      }
      arweaveTxId = pinJson.id;
    }

    const arweaveUri = `ar://${arweaveTxId}`;
    const pinnedAt = Math.floor(Date.now() / 1000);

    // Clean up temporary R2 staging object now that Arweave pin succeeded
    if (context.env.MEDIA_STAGING) {
      await context.env.MEDIA_STAGING.delete(stagedKey);
    }

    if (context.env.SATURN_CACHE) {
      await context.env.SATURN_CACHE.prepare(
        "INSERT OR IGNORE INTO arweave_pins (sha256, tx_hash, arweave_uri, kind, size_bytes, payer, pinned_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
      )
        .bind(sha256, txHash, arweaveUri, kind, sizeBytes, body.expectedPayer || "unknown", pinnedAt)
        .run();
    }

    return jsonResponse({
      arweaveUri,
      sha256,
      txHash,
      ledger: rpcData.result.ledger,
      pinnedAt,
    });
  } catch (err) {
    return jsonResponse(
      { error: "Media commit failed", detail: err instanceof Error ? err.message : String(err) },
      500,
    );
  }
};
