import type { SaturnPagesEnv } from "../_types";
import { jsonResponse, sha256Hex } from "../_types";

const MAX_TOKEN_BYTES = 2 * 1024 * 1024; // 2 MB
const BASE_NFT_QUOTA_BYTES = 25 * 1024 * 1024; // 25 MB included in 50 XLM deploy fee
const HARD_MAX_NFT_BYTES = 200 * 1024 * 1024; // 200 MB hard ceiling

/**
 * POST /api/media/stage
 *
 * Stage 1 of Saturn's Two-Stage Paid Arweave Pipeline (Zero Background Workers):
 * - Validates file size (`<= 2 MB` for token icons; `<= 25 MB` base quota for NFT bundles).
 * - Computes SHA-256 content hash and stages payload in Cloudflare R2 (`saturn-media-staging`),
 *   where an R2 native 24h object lifecycle rule automatically deletes unpaid uploads.
 */
export const onRequestPost: PagesFunction<SaturnPagesEnv> = async (context) => {
  try {
    const formData = await context.request.formData();
    const kind = String(formData.get("kind") || "token");
    const file = formData.get("file");

    if (kind !== "token" && kind !== "nft-bundle") {
      return jsonResponse({ error: "Invalid kind: expected 'token' or 'nft-bundle'" }, 400);
    }
    if (!file || typeof file === "string") {
      return jsonResponse({ error: "Missing binary 'file' field in multipart upload" }, 400);
    }

    const blob = file as File;
    const sizeBytes = blob.size;
    if (sizeBytes <= 0) {
      return jsonResponse({ error: "Empty file upload rejected" }, 400);
    }

    if (kind === "token" && sizeBytes > MAX_TOKEN_BYTES) {
      return jsonResponse(
        {
          error: `Token icon/metadata exceeds 2 MB limit (${(sizeBytes / (1024 * 1024)).toFixed(2)} MB)`,
          maxBytes: MAX_TOKEN_BYTES,
        },
        413,
      );
    }
    if (kind === "nft-bundle" && sizeBytes > HARD_MAX_NFT_BYTES) {
      return jsonResponse(
        { error: "NFT bundle exceeds 200 MB hard safety cap", maxBytes: HARD_MAX_NFT_BYTES },
        413,
      );
    }

    const arrayBuffer = await blob.arrayBuffer();
    const sha256 = await sha256Hex(arrayBuffer);
    const overageBytes = kind === "nft-bundle" ? Math.max(0, sizeBytes - BASE_NFT_QUOTA_BYTES) : 0;
    const overageMb = overageBytes > 0 ? Math.ceil(overageBytes / (1024 * 1024)) : 0;
    const stagedKey = `stage/${sha256}`;

    if (context.env.MEDIA_STAGING) {
      await context.env.MEDIA_STAGING.put(stagedKey, arrayBuffer, {
        httpMetadata: {
          contentType: blob.type || "application/octet-stream",
        },
        customMetadata: {
          kind,
          sha256,
          fileName: blob.name || "asset",
          sizeBytes: String(sizeBytes),
          overageMb: String(overageMb),
          stagedAt: String(Math.floor(Date.now() / 1000)),
        },
      });
    }

    return jsonResponse({
      sha256,
      kind,
      sizeBytes,
      overageMb,
      stagedKey,
      expiresInSecs: 86_400, // Native R2 24h lifecycle expiry — zero cron worker needed
      storageMode: context.env.MEDIA_STAGING ? "r2" : "dev-ephemeral",
    });
  } catch (err) {
    return jsonResponse(
      { error: "Failed to stage media upload", detail: err instanceof Error ? err.message : String(err) },
      500,
    );
  }
};
