import { randomUUID } from "node:crypto";

import type { MiraChatSettings } from "@homelab/contracts/mira";
import {
    connectedBrowserScope,
    miraBrowserAccessListSchema,
    miraBrowserAccessStopSchema,
    type MiraBrowserAccessSummary,
    publicBrowserScope,
} from "@homelab/contracts/miraBrowser";
import type { TransactionSQL } from "bun";
import * as v from "valibot";

import { browserWorkerGrant } from "../browsing/wire";
import { browserNetworkForOwner } from "../config/environment";
import { miraManualRunAllowed } from "./approvalPolicy";
import { reserveDefaultBrowserProfile } from "./browserDefaultProfile";
import { retireBrowserCommands } from "./browserRetirement";
import { validateMiraModelSelection } from "./chatSettings";
import {
    auditMira,
    type MiraContext,
    MiraFailure,
    type MiraQuery,
    miraTransaction,
} from "./context";

type Policy = Pick<
    ReturnType<typeof browserWorkerGrant>,
    "origins" | "initialUrl" | "mode"
> & { connected?: true; networkVersion?: 2 };
interface AccessRow {
    downloadOrigin: string | null;
    downloadApproval: string | null;
    id: string;
    conversationId: string;
    runId: string | null;
    runLease: string | null;
    mode: "view" | "control";
    state: "pending" | "active" | "stopping" | "closed";
    hostToken: string | null;
    policy: Policy | null;
    expiresAt: Date | null;
    available: boolean;
    retained: boolean;
    slept: boolean;
    placement: "windows" | "server" | null;
    controller: "mira" | "human";
    epoch: string | null;
    validForMs: number;
}
function human(context: MiraContext) {
    if (context.run || context.actor !== `human:${context.owner}`)
        throw new MiraFailure(
            "FORBIDDEN",
            "Browser access requires a signed-in operator."
        );
}
/**
 * Serialize browser controls with the account's other human grants.
 * @param query - Owning transaction.
 * @param owner - Verified account identity.
 * @returns Completion once concurrent grant changes are excluded.
 */
export async function lockBrowserOwner(query: TransactionSQL, owner: string) {
    await query`SELECT pg_advisory_xact_lock(hashtextextended(${`mira:controls:${owner}`},0))`;
}
function summary(row: AccessRow): MiraBrowserAccessSummary {
    let state: MiraBrowserAccessSummary["state"] = row.state;
    if ((state === "pending" || state === "active") && !row.available)
        state = "unavailable";
    else if (state === "active" && row.retained) state = "held";
    return {
        id: row.id,
        runId: row.runId,
        mode: row.mode,
        state,
        expiresAt: row.expiresAt?.toISOString() ?? null,
        origins: row.policy?.origins ?? [],
        initialUrl: row.policy?.initialUrl ?? null,
    };
}
/**
 * Read private grant authority for trusted host and command boundaries.
 * @param query - Product connection or transaction holding the owner lock for mutations.
 * @param owner - Verified account.
 * @param id - Exact grant identity.
 * @returns Current authority, including private host identity; never expose this through an API.
 */
export async function readBrowserAccess(
    query: MiraQuery,
    owner: string,
    id: string
): Promise<AccessRow | undefined> {
    const [row] = await query<AccessRow[]>`
        SELECT g.id,g.conversation_id AS "conversationId",g.run_id AS "runId",g.run_lease AS "runLease",g.mode,g.state,g.host_token AS "hostToken",(g.policy - 'delegated') AS policy,g.download_origin AS "downloadOrigin",g.download_approval AS "downloadApproval",g.expires_at AS "expiresAt",coalesce(console.controller,'mira') AS controller,
            console.epoch,g.retained,g.slept,
            CASE WHEN p.id IS NULL THEN NULL WHEN p.desktop_connection_id IS NULL THEN 'server' ELSE 'windows' END AS placement,
            (g.state IN ('pending','active') AND (g.expires_at IS NULL OR g.expires_at>clock_timestamp())
                AND (NOT (g.policy ? 'connected') OR (g.policy->>'networkVersion'='2' AND r.automation_id IS NULL AND ${browserNetworkForOwner(owner)}))
                AND (g.run_id IS NULL OR (r.manual AND NOT r.cancel_requested))
                AND ((r.state='running' AND r.lease_token=g.run_lease AND r.lease_expires_at>clock_timestamp() AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp()))
                    OR (g.retained AND (r.id IS NULL OR r.state='completed') AND console.controller='human'
                        AND r.automation_id IS NULL AND r.task_id IS NULL AND c.archived_at IS NULL
                        AND (r.id IS NULL OR p.id IS NOT NULL)))
                AND c.deleted_at IS NULL AND c.archived_at IS NULL AND coalesce(u.enabled,true) AND b.enabled
                AND (r.automation_id IS NULL OR (a.deleted_at IS NULL AND s.enabled AND
                    (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR i.enabled)))
                AND (NOT (g.policy ? 'delegated') OR (
                    r.automation_id IS NULL AND r.task_id IS NULL AND c.archived_at IS NULL))
                AND g.controls=jsonb_build_array(coalesce(u.version,1),b.version,a.version,s.version,
                    CASE WHEN a.schedule->>'event'='agentmail' THEN i.version END)) IS TRUE AS available,
            -- An operator grant can have no run or expiry. Its host still renews every five seconds.
            greatest(0,least(5000,coalesce(floor(extract(epoch FROM (least(g.expires_at,
                CASE WHEN r.state='running' THEN r.lease_expires_at END,
                CASE WHEN r.state='running' THEN r.started_at+nullif(r.budget_seconds,0)*interval '1 second' END)-clock_timestamp()))*1000),5000)))::int AS "validForMs"
        FROM mira_browser_access g JOIN mira_conversations c ON c.id=g.conversation_id AND c.owner=g.owner
        LEFT JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner AND r.conversation_id=c.id
        LEFT JOIN mira_browser_consoles console ON console.access_id=g.id
        LEFT JOIN mira_browser_processes p ON p.access_id=g.id AND p.state='active' AND p.phase='created' AND p.lease_expires_at>clock_timestamp()
        LEFT JOIN mira_switches u ON u.owner=g.owner AND u.key='autonomy'
        LEFT JOIN mira_switches b ON b.owner=g.owner AND b.key='computer:browser'
        LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
        LEFT JOIN mira_switches s ON s.owner=g.owner AND s.key='automation:'||a.id::text
        LEFT JOIN mira_switches i ON i.owner=g.owner AND i.key='integration:agentmail'
        WHERE g.id=${id} AND g.owner=${owner}`;
    return row;
}

/** Hand a running chat's live tabs to the operator, under the owner's controls lock.
 * @returns Whether the operator holds the live process after the transition.
 */
export async function retainChatBrowser(
    query: TransactionSQL,
    owner: string,
    run: { id: string; leaseToken: string }
) {
    const [candidate] = await query<{ id: string }[]>`
        SELECT g.id FROM mira_browser_access g JOIN mira_runs r ON r.id=g.run_id AND r.owner=g.owner
        JOIN mira_browser_processes p ON p.access_id=g.id
        WHERE g.owner=${owner} AND g.run_id=${run.id} AND g.run_lease=${run.leaseToken} AND g.state='active'
            AND r.manual AND r.automation_id IS NULL AND r.task_id IS NULL AND g.policy ? 'delegated'
            AND p.state='active' AND p.phase='created' AND p.lease_expires_at>clock_timestamp()
            AND NOT EXISTS(SELECT 1 FROM mira_browser_commands b JOIN mira_tool_receipts t ON t.id=b.id
                WHERE b.access_id=g.id AND (b.state IN ('queued','claimed','completed') OR (b.state='consumed' AND t.state='running')))`;
    if (!candidate) return false;
    const access = await readBrowserAccess(query, owner, candidate.id);
    if (!access?.available) return false;
    if (access.retained) return true;
    await query`UPDATE mira_browser_access SET retained=true,download_origin=NULL,download_approval=NULL WHERE id=${candidate.id}`;
    // A human already operating the browser keeps their current gesture and viewport.
    await query`UPDATE mira_browser_consoles SET controller='human',epoch=${randomUUID()},attempts='[]'::jsonb,frame=NULL,frame_at=NULL WHERE access_id=${candidate.id} AND controller='mira'`;
    await auditMira(
        query,
        { owner, actor: `mira:${run.id}` },
        "browser.held_for_chat",
        candidate.id
    );
    return true;
}

/** Start the configured browser for requested manual work without a separate website grant.
 * @param context - Fenced tool actor. The database supplies all permission and ownership decisions.
 * @param initialUrl - Requested website, or the blank marker to resume the chat's existing tabs.
 * @param profile - Use Mira's dedicated saved profile or a fresh temporary session.
 * @returns Browser status, with operator stop and account pauses enforced.
 */
export async function requestPublicBrowser(
    context: MiraContext,
    initialUrl = "about:blank",
    profile: "saved" | "temporary" = "saved"
) {
    if (!context.run || context.actor !== `mira:${context.run.id}`)
        throw new MiraFailure("FORBIDDEN", "A running chat is required.");
    return reserveBrowserAccess(
        context,
        {
            initialUrl,
        },
        profile === "saved"
    );
}

/** Open an operator's browser, creating an empty local draft only on explicit launch.
 * @returns The chat's current browser grant.
 */
export function openChatBrowser(
    context: MiraContext,
    conversationId: string,
    initialSettings?: MiraChatSettings,
    resumeFrom?: string
) {
    human(context);
    return reserveBrowserAccess(
        context,
        { conversationId, initialUrl: "about:blank", initialSettings, resumeFrom },
        true
    );
}

async function reserveBrowserAccess(
    context: MiraContext,
    request: {
        conversationId?: string;
        resumeFrom?: string | undefined;
        initialUrl: string;
        initialSettings?: MiraChatSettings | undefined;
    },
    savedProfile: boolean
): Promise<MiraBrowserAccessSummary> {
    const connected = browserNetworkForOwner(context.owner);
    let policy: Policy;
    try {
        const { origins, initialUrl, mode } = browserWorkerGrant({
            origins: [connected ? connectedBrowserScope : publicBrowserScope],
            initialUrl: request.initialUrl,
            mode: "control",
        });
        policy = {
            origins,
            initialUrl,
            mode,
            ...(connected ? { connected: true, networkVersion: 2 } : {}),
        };
    } catch {
        throw new MiraFailure(
            "BAD_REQUEST",
            "Choose an HTTP(S) website within the browser's network."
        );
    }
    return context.client.begin(async (query) => {
        await lockBrowserOwner(query, context.owner);
        if (request.initialSettings && request.conversationId) {
            await validateMiraModelSelection(query, request.initialSettings);
            const [created] = await query<
                { id: string }[]
            >`INSERT INTO mira_conversations(id,owner,title,settings)
                VALUES(${request.conversationId},${context.owner},'New conversation',${JSON.stringify(request.initialSettings)}::text::jsonb)
                ON CONFLICT (id) DO NOTHING RETURNING id`;
            if (created)
                await auditMira(query, context, "conversation.created", created.id);
        }
        const run = context.run;
        if (run && !(await miraManualRunAllowed(query, context)))
            throw new MiraFailure(
                "FORBIDDEN",
                "Only an active manual chat can open its browser."
            );
        const [chat] = await query<{ id: string; controls: unknown }[]>`
            SELECT c.id,jsonb_build_array(coalesce(u.version,1),b.version,NULL,NULL,NULL) AS controls
            FROM mira_conversations c LEFT JOIN mira_switches u ON u.owner=c.owner AND u.key='autonomy'
            JOIN mira_switches b ON b.owner=c.owner AND b.key='computer:browser' AND b.enabled
            WHERE c.owner=${context.owner} AND c.deleted_at IS NULL AND c.archived_at IS NULL AND coalesce(u.enabled,true)
                AND c.id=coalesce(${request.conversationId ?? null}::uuid,(SELECT r.conversation_id FROM mira_runs r
                    WHERE r.id=${run?.id ?? null}::uuid AND r.owner=c.owner AND r.manual AND r.task_id IS NULL
                    AND r.automation_id IS NULL AND r.state='running' AND NOT r.cancel_requested
                    AND r.lease_token=${run?.leaseToken ?? null}::uuid AND r.lease_expires_at>clock_timestamp()
                    AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp()))) FOR SHARE OF c`;
        if (!chat)
            throw new MiraFailure(
                "PRECONDITION_FAILED",
                "Enable browser access and open an active chat."
            );
        if (request.resumeFrom) {
            const previous = await readBrowserAccess(
                query,
                context.owner,
                request.resumeFrom
            );
            if (previous?.conversationId !== chat.id)
                throw new MiraFailure(
                    "NOT_FOUND",
                    "This chat's former browser is unavailable."
                );
            if (previous.state !== "closed" || !previous.slept) return summary(previous);
            const [latest] = await query<
                { id: string }[]
            >`SELECT id FROM mira_browser_access WHERE conversation_id=${chat.id} AND owner=${context.owner} ORDER BY created_at DESC,id DESC LIMIT 1`;
            if (latest!.id !== previous.id)
                return summary(
                    (await readBrowserAccess(query, context.owner, latest!.id))!
                );
        }
        const [live] = await query<
            { id: string; profileId: string | null }[]
        >`SELECT id,profile_id AS "profileId" FROM mira_browser_access
            WHERE conversation_id=${chat.id} AND owner=${context.owner} AND state IN ('pending','active')`;
        if (run) {
            const [previous] = await query<
                { id: string; slept: boolean }[]
            >`SELECT id,slept FROM mira_browser_access WHERE owner=${context.owner} AND run_id=${run.id} ORDER BY created_at DESC,id DESC LIMIT 1`;
            if (previous && !previous.slept && previous.id !== live?.id)
                throw new MiraFailure(
                    "FORBIDDEN",
                    "The operator stopped this run's browser. Start a new message to browse again."
                );
        }
        if (live) {
            const access = await readBrowserAccess(query, context.owner, live.id);
            if (!access?.available)
                throw new MiraFailure(
                    "CONFLICT",
                    "The browser is closing. Try again shortly."
                );
            if (Boolean(access.policy?.connected) !== connected)
                throw new MiraFailure(
                    "CONFLICT",
                    "This browser uses an earlier network scope. Close it before opening the new scope."
                );
            if (
                !run ||
                (!access.retained &&
                    access.runId === run.id &&
                    access.runLease === run.leaseToken)
            )
                return summary(access);
            if (!access.retained || Boolean(live.profileId) !== savedProfile)
                throw new MiraFailure(
                    "CONFLICT",
                    "This chat already has a browser using another profile or run."
                );
            // Native input holds this lock before the account lock. Never wait in reverse order.
            const [input] = await query<
                { available: boolean }[]
            >`SELECT pg_try_advisory_xact_lock(hashtextextended(${"mira:browser:input:" + live.id},0)) AS available`;
            const [idle] = await query<
                { id: string }[]
            >`SELECT access_id AS id FROM mira_browser_consoles WHERE access_id=${live.id}
                AND controller='human' AND state='idle' FOR UPDATE`;
            if (!idle || !input?.available)
                throw new MiraFailure(
                    "CONFLICT",
                    "The operator is using a browser control. Try again after the operation."
                );
            await query`UPDATE mira_browser_access SET run_id=${run.id},run_lease=${run.leaseToken},retained=false,
                download_origin=NULL,download_approval=NULL WHERE id=${live.id}`;
            await query`UPDATE mira_browser_consoles SET controller='mira',epoch=${randomUUID()},attempts='[]'::jsonb,frame=NULL,frame_at=NULL WHERE access_id=${live.id}`;
            await auditMira(query, context, "browser.resumed_for_chat", live.id);
            return summary((await readBrowserAccess(query, context.owner, live.id))!);
        }
        const [limits] = await query<
            { busy: boolean; recent: number }[]
        >`SELECT coalesce(bool_or(state<>'closed'),false) AS busy,
            count(*) FILTER (WHERE created_at>clock_timestamp()-interval '1 hour')::int AS recent FROM mira_browser_access WHERE owner=${context.owner}
            AND (state<>'closed' OR created_at>clock_timestamp()-interval '1 hour')`;
        if (limits!.busy || limits!.recent >= 20)
            throw new MiraFailure(
                "PRECONDITION_FAILED",
                "Finish the other browser session or wait for the browser request limit."
            );
        const profile = savedProfile
            ? await reserveDefaultBrowserProfile(
                  query,
                  context,
                  policy.origins,
                  connected
              )
            : null;
        const id = Bun.randomUUIDv7();
        await query`INSERT INTO mira_browser_access(id,owner,conversation_id,run_id,run_lease,controls,mode,policy,profile_id,retained)
            VALUES(${id},${context.owner},${chat.id},${run?.id ?? null},${run?.leaseToken ?? null},${JSON.stringify(chat.controls)}::text::jsonb,
                'control',${JSON.stringify({ ...policy, delegated: true })}::text::jsonb,${profile},${!run})`;
        await query`INSERT INTO mira_browser_consoles(access_id,controller,epoch) VALUES(${id},${run ? "mira" : "human"},${randomUUID()})`;
        await auditMira(query, context, "browser.access_requested", id);
        return summary((await readBrowserAccess(query, context.owner, id))!);
    });
}

/**
 * List recent owned browser grants without executor lease or host-token disclosure.
 * @param context - Signed-in human context.
 * @param filter - An exact run, the open browser in a conversation, or recent account history.
 * @returns The current conversation browser or at most fifty historical grant summaries.
 */
export async function listMiraBrowserAccess(
    context: MiraContext,
    filter?: v.InferOutput<typeof miraBrowserAccessListSchema>
): Promise<MiraBrowserAccessSummary[]> {
    human(context);
    const scope = v.parse(miraBrowserAccessListSchema, filter);
    const db = context.client;
    const rows =
        scope && "conversationId" in scope
            ? await db<{ id: string }[]>`
            SELECT g.id FROM mira_browser_access g
            JOIN mira_conversations c ON c.id=g.conversation_id AND c.owner=g.owner
            WHERE g.owner=${context.owner} AND g.state<>'closed' AND c.id=${scope.conversationId}
                AND c.deleted_at IS NULL AND c.archived_at IS NULL`
            : await db<{ id: string }[]>`
            SELECT id FROM mira_browser_access WHERE owner=${context.owner}
                AND (${scope?.runId ?? null}::uuid IS NULL OR run_id=${scope?.runId ?? null}::uuid)
            ORDER BY created_at DESC,id DESC LIMIT 50`;
    const result: MiraBrowserAccessSummary[] = [];
    for (const item of rows) {
        const row = await readBrowserAccess(context.client, context.owner, item.id);
        if (row) result.push(summary(row));
    }
    return result;
}

/**
 * Revoke access immediately without claiming that an already started browser has stopped.
 * @param context - Signed-in human; a new MFA challenge is not required for stopping.
 * @param input - Owned grant identity.
 * @returns Completion; active grants remain reserved until trusted host cleanup is confirmed.
 */
export async function stopMiraBrowserAccess(
    context: MiraContext,
    input: unknown
): Promise<void> {
    if (!context.run) human(context);
    const { id } = v.parse(miraBrowserAccessStopSchema, input);
    await context.client.begin(async (query) => {
        await lockBrowserOwner(query, context.owner);
        if (context.run) {
            const access = await readBrowserAccess(query, context.owner, id);
            if (
                !(await miraManualRunAllowed(query, context)) ||
                access?.runId !== context.run.id ||
                access.runLease !== context.run.leaseToken
            )
                throw new MiraFailure(
                    "FORBIDDEN",
                    "Only this active run's browser can be closed."
                );
        }
        const [row] = await query<
            { id: string }[]
        >`UPDATE mira_browser_access SET slept=false,state=CASE WHEN state='pending' THEN 'closed' WHEN state='active' THEN 'stopping' ELSE state END,
            closed_at=CASE WHEN state='pending' THEN clock_timestamp() ELSE closed_at END,policy=NULL
            WHERE id=${id} AND owner=${context.owner} AND (state IN ('pending','active') OR slept) RETURNING id`;
        if (row) {
            await retireBrowserCommands(query, context.owner, id);
            await auditMira(query, context, "browser.access_stopped", id);
        }
    });
}

/**
 * Claim a pending chat browser after rechecking its current owner, actor and account controls.
 * @param context - Trusted host context; the current grant selects its run or signed-in operator.
 * @param id - Exact grant identity.
 * @returns Private host token and immutable policy; never serialize the token to Chat or human APIs.
 */
export async function claimMiraBrowserAccess(context: MiraContext, id: string) {
    v.parse(v.pipe(v.string(), v.uuid()), id);
    if (context.actor !== "browser:host")
        throw new MiraFailure("FORBIDDEN", "Only the browser host can claim a session.");
    return miraTransaction(context, async (query) => {
        await lockBrowserOwner(query, context.owner);
        const row = await readBrowserAccess(query, context.owner, id);
        if (
            !row?.available ||
            row.state !== "pending" ||
            row.validForMs <= 0 ||
            !row.policy
        )
            throw new MiraFailure(
                "FORBIDDEN",
                "Browser access is no longer available for this run."
            );
        const hostToken = randomUUID();
        await query`UPDATE mira_browser_access SET state='active',host_token=${hostToken},claimed_at=clock_timestamp() WHERE id=${id}`;
        return {
            id,
            hostToken,
            conversationId: row.conversationId,
            policy: row.policy,
            expiresAt: row.expiresAt?.toISOString() ?? null,
        };
    });
}

/**
 * Recheck the immutable host claim and the grant's current controller and scope.
 * @param context - Trusted supervisor's current executor context.
 * @param input - Private host token and required view/control scope.
 * @returns At most five seconds of authority; the host must check after work and never replay input.
 */
export async function requireMiraBrowserAccess(
    context: MiraContext,
    input: { id: string; hostToken: string; mode: "view" | "control" }
) {
    v.parse(
        v.strictObject({
            id: v.pipe(v.string(), v.uuid()),
            hostToken: v.pipe(v.string(), v.uuid()),
            mode: v.picklist(["view", "control"]),
        }),
        input
    );
    if (context.actor !== "browser:host")
        throw new MiraFailure(
            "FORBIDDEN",
            "Only the browser host can renew this permit."
        );
    return miraTransaction(context, async (query) => {
        await lockBrowserOwner(query, context.owner);
        const row = await readBrowserAccess(query, context.owner, input.id);
        if (
            !row?.available ||
            row.state !== "active" ||
            row.hostToken !== input.hostToken ||
            (input.mode === "control" && row.mode !== "control") ||
            row.validForMs <= 0
        )
            throw new MiraFailure(
                "FORBIDDEN",
                "Browser access is no longer available for this action."
            );
        return { validForMs: row.validForMs, controller: row.controller };
    });
}

/**
 * Release a claimed slot only after the trusted host has proved container absence.
 * @param context - Supervisor context retaining the original owner and run lease even after cancellation.
 * @param input - Exact private claim token; human and model endpoints never expose this operation.
 * @returns Idempotent completion; a wrong claim cannot unblock replacement.
 */
export async function closeMiraBrowserAccess(
    context: MiraContext,
    input: { id: string; hostToken: string }
): Promise<void> {
    v.parse(
        v.strictObject({
            id: v.pipe(v.string(), v.uuid()),
            hostToken: v.pipe(v.string(), v.uuid()),
        }),
        input
    );
    if (context.actor !== "browser:host")
        throw new MiraFailure(
            "FORBIDDEN",
            "Only the browser host can release a session."
        );
    await miraTransaction(context, async (query) => {
        await lockBrowserOwner(query, context.owner);
        const live = await query<
            { id: string }[]
        >`SELECT p.id FROM mira_browser_processes p JOIN mira_browser_access g ON g.id=p.access_id WHERE p.access_id=${input.id} AND p.state<>'removed' AND g.owner=${context.owner} AND g.host_token=${input.hostToken}`;
        if (live.length > 0)
            throw new MiraFailure(
                "PRECONDITION_FAILED",
                "Browser process cleanup must be confirmed first."
            );
        const [row] = await query<
            { id: string }[]
        >`UPDATE mira_browser_access SET state='closed',closed_at=clock_timestamp(),policy=NULL
            WHERE id=${input.id} AND owner=${context.owner}
                AND host_token=${input.hostToken} AND state IN ('active','stopping') RETURNING id`;
        if (row)
            await auditMira(
                query,
                { owner: context.owner, actor: "browser:cleanup" },
                "browser.access_closed",
                input.id
            );
    });
}

/** Release the model's control, leaving settled live tabs with the signed-in operator.
 * @param context - Current fenced manual tool actor.
 * @returns Whether an owned session was found; cleanup completion is reported separately.
 */
export async function closeRunBrowser(context: MiraContext) {
    const run = context.run;
    if (!run || context.actor !== `mira:${run.id}`)
        throw new MiraFailure("FORBIDDEN", "A running chat is required.");
    const retained = await context.client.begin(async (query) => {
        await lockBrowserOwner(query, context.owner);
        if (!(await miraManualRunAllowed(query, context)))
            throw new MiraFailure("FORBIDDEN", "The browser run is no longer active.");
        return retainChatBrowser(query, context.owner, run);
    });
    if (retained) return { state: "held" };
    const [access] = await context.client<
        { id: string }[]
    >`SELECT id FROM mira_browser_access WHERE owner=${context.owner} AND run_id=${context.run.id} AND run_lease=${context.run.leaseToken} ORDER BY created_at DESC LIMIT 1`;
    if (!access) return { state: "closed" };
    await stopMiraBrowserAccess(context, access);
    const current = await readBrowserAccess(context.client, context.owner, access.id);
    return { state: current?.state ?? "closed" };
}
