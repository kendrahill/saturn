import type { SaturnPagesEnv } from "../_types";
import { jsonResponse } from "../_types";
import { verifyAdminRequest } from "./_auth";

/**
 * GET /api/admin/status
 * Cryptographically gated by SEP-10 / Ed25519 signature verified against on-chain `Governance.get_admin()`.
 * Returns live Classic `G_COLLECTOR` XLM balance (for 1-click Sweep -> FeeRouter) and protocol telemetry.
 */
export const onRequestGet: PagesFunction<SaturnPagesEnv> = async (context) => {
  const auth = await verifyAdminRequest(context.request, context.env);
  if (!auth.ok) {
    return jsonResponse({ error: auth.error }, auth.status);
  }

  let collectorXlmBalance = "0.0000000";
  const collector = context.env.G_COLLECTOR_ADDRESS;
  const horizonUrl = context.env.HORIZON_URL || "https://horizon-testnet.stellar.org";

  if (collector) {
    try {
      const res = await fetch(`${horizonUrl}/accounts/${collector}`);
      if (res.ok) {
        const acct = (await res.json()) as {
          balances?: Array<{ asset_type: string; balance: string }>;
        };
        const native = acct.balances?.find((b) => b.asset_type === "native");
        if (native) collectorXlmBalance = native.balance;
      }
    } catch {
      // Non-fatal Horizon fetch failure
    }
  }

  return jsonResponse({
    admin: auth.admin,
    network: context.env.STELLAR_NETWORK || "testnet",
    gCollector: collector || null,
    collectorXlmBalance,
    feeRouterId: context.env.FEE_ROUTER_ID || null,
    governanceId: context.env.GOVERNANCE_CONTRACT_ID || null,
    timestamp: Math.floor(Date.now() / 1000),
  });
};
