import type { SaturnPagesEnv } from "./_types";
import { jsonResponse } from "./_types";

/**
 * GET /api/tokens?q=&limit=50
 * Optional Cloudflare D1 Read Cache for Explorer metadata & search.
 * All balances, stakes, SP, rewards, and locks always read directly from Soroban RPC on the client.
 */
export const onRequestGet: PagesFunction<SaturnPagesEnv> = async (context) => {
  const url = new URL(context.request.url);
  const q = (url.searchParams.get("q") || "").trim().toLowerCase();
  const limit = Math.max(1, Math.min(100, Number(url.searchParams.get("limit") || 50)));

  if (!context.env.SATURN_CACHE) {
    return jsonResponse({ tokens: [], source: "rpc-only" });
  }

  try {
    const stmt = q
      ? context.env.SATURN_CACHE.prepare(
          `SELECT * FROM token_metadata_cache
           WHERE lower(symbol) LIKE ? OR lower(name) LIKE ? OR lower(token_id) LIKE ?
           ORDER BY is_strn DESC, spotlight_until DESC, volume_24h_xlm DESC
           LIMIT ?`,
        ).bind(`%${q}%`, `%${q}%`, `%${q}%`, limit)
      : context.env.SATURN_CACHE.prepare(
          `SELECT * FROM token_metadata_cache
           ORDER BY is_strn DESC, spotlight_until DESC, volume_24h_xlm DESC
           LIMIT ?`,
        ).bind(limit);

    const { results } = await stmt.all();
    return jsonResponse({ tokens: results || [], source: "d1-cache" });
  } catch (err) {
    return jsonResponse(
      { tokens: [], source: "rpc-fallback", error: err instanceof Error ? err.message : String(err) },
      200,
    );
  }
};
