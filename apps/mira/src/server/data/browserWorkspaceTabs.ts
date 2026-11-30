import {
    type MiraBrowserSavedTabs,
    miraBrowserSavedTabsSchema,
    type MiraBrowserTabs,
} from "@homelab/contracts/miraBrowser";
import type { SQL } from "bun";
import * as v from "valibot";

import { browserUrl } from "../browsing/policy";
import { type BrowserCommandClaim, browserHostContext } from "./browserCommands";

// Credentials sometimes appear in paths rather than the query string. Ambiguous paths restore the origin.
function savedAddress(value: string | null, origins: readonly string[]): string | null {
    if (!value) return null;
    try {
        const url = new URL(browserUrl(value, origins));
        if (
            /(?:auth|login|logout|callback|verify|invite|token|reset|session|secret|password|sign[-_]?in|magic[-_]?link)/iu.test(
                url.pathname
            ) ||
            !/^[a-z0-9._~/-]*$/iu.test(url.pathname) ||
            url.pathname
                .split("/")
                .some(
                    (segment) =>
                        segment.length > 24 ||
                        /[A-Za-z]{5}[0-9][A-Za-z0-9]{8}/u.test(segment)
                )
        )
            return url.origin + "/";
        return url.origin + url.pathname;
    } catch {
        return null;
    }
}

/** Read only this chat/profile/host's safe tab locations before starting a new browser.
 * @returns A validated tab order and selected index, or undefined for first use.
 */
export async function readBrowserWorkspaceTabs(
    client: SQL,
    conversationId: string,
    binding: string | null,
    origins: readonly string[],
    initialUrl: string
) {
    if (!binding) return;
    const [row] = await client<
        { tabs: unknown }[]
    >`SELECT tabs FROM mira_browser_workspaces WHERE conversation_id=${conversationId} AND host_binding=${binding}`;
    const parsed = v.safeParse(miraBrowserSavedTabsSchema, row?.tabs);
    if (!parsed.success || parsed.output.selected >= parsed.output.urls.length) return;
    const urls = parsed.output.urls.map((url) => savedAddress(url, origins));
    let selected = parsed.output.selected;
    if (initialUrl !== "about:blank") {
        const chosen = urls.indexOf(initialUrl);
        if (chosen !== -1) selected = chosen;
        else if (urls.length < 8) {
            selected = urls.length;
            urls.push(initialUrl);
        } else urls[selected] = initialUrl;
    }
    return { urls, selected };
}

/** Checkpoint a running native workspace and atomically retire an unobserved operator-owned process.
 * @returns The control generation and whether the trusted host should shut down its process now.
 */
export async function checkpointBrowserWorkspace(
    client: SQL,
    claim: BrowserCommandClaim,
    binding: string | null,
    tabs: MiraBrowserTabs | null,
    idle: boolean,
    previousEpoch: string | null,
    loadingAddresses?: Map<string, string>
) {
    return client.begin(async (query) => {
        const { context, access, accessId } = await browserHostContext(
            client,
            query,
            claim
        );
        if (binding && tabs && access.policy) {
            const snapshot: MiraBrowserSavedTabs = {
                urls: tabs.items.map((tab) => {
                    // A restored address belongs only to its original tab until a document commits.
                    // Keep this fallback private to persistence; it cannot establish a download origin.
                    if (tab.url) loadingAddresses?.delete(tab.id);
                    return savedAddress(
                        tab.url ?? loadingAddresses?.get(tab.id) ?? null,
                        access.policy!.origins
                    );
                }),
                selected: tabs.items.findIndex((tab) => tab.id === tabs.selectedId),
            };
            if (snapshot.selected >= 0) {
                const encoded = JSON.stringify(snapshot);
                // Repeated passive reads should not lock or rewrite an unchanged tab record.
                await query`INSERT INTO mira_browser_workspaces(conversation_id,host_binding,tabs)
                    SELECT ${access.conversationId},${binding},${encoded}::text::jsonb
                    WHERE NOT EXISTS(SELECT 1 FROM mira_browser_workspaces WHERE conversation_id=${access.conversationId} AND host_binding=${binding} AND tabs=${encoded}::text::jsonb)
                    ON CONFLICT(conversation_id,host_binding) DO UPDATE SET tabs=excluded.tabs`;
            }
        }
        if (!idle || access.epoch !== previousEpoch)
            return { sleep: false, epoch: access.epoch };
        const [retired] = await query<
            { id: string }[]
        >`UPDATE mira_browser_access g SET state='stopping',policy=NULL,slept=${access.retained || access.controller === "mira"} WHERE id=${accessId} AND owner=${context.owner}
            AND state='active' AND NOT EXISTS(SELECT 1 FROM mira_browser_commands b JOIN mira_tool_receipts t ON t.id=b.id WHERE b.access_id=g.id AND (b.state IN ('queued','claimed','completed') OR (b.state='consumed' AND t.state='running'))) AND EXISTS(SELECT 1 FROM mira_browser_consoles c WHERE c.access_id=g.id AND c.state='idle')
            RETURNING id`;
        return { sleep: Boolean(retired), epoch: access.epoch };
    });
}
