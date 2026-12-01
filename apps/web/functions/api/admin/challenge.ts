import type { SaturnPagesEnv } from "../_types";
import { jsonResponse } from "../_types";
import { fetchOnChainGovernanceAdmin, issueAdminChallenge } from "./_auth";

/**
 * GET /api/admin/challenge?account=G...
 * Issues a short-lived SEP-10 / Ed25519 challenge strictly for the live on-chain `Governance.get_admin()`.
 */
export const onRequestGet: PagesFunction<SaturnPagesEnv> = async (context) => {
  const url = new URL(context.request.url);
  const account = url.searchParams.get("account")?.trim() || "";
  if (!account.startsWith("G") || account.length !== 56) {
    return jsonResponse({ error: "Invalid Stellar G... public key" }, 400);
  }

  const onChainAdmin = await fetchOnChainGovernanceAdmin(context.env);
  if (!onChainAdmin || onChainAdmin !== account) {
    return jsonResponse({ error: "Forbidden: account is not on-chain Governance.get_admin()" }, 403);
  }

  const issued = await issueAdminChallenge(context.env, account);
  return jsonResponse(issued);
};
