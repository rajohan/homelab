import type { miraBrowserHumanCommandSchema } from "@homelab/contracts/miraBrowser";
import type {
    desktopBrowserDeviceNavigationSchema,
    desktopBrowserNavigationResultSchema,
} from "@homelab/contracts/miraDesktopBrowserDevice";
import { enqueueMiraBrowserHumanCommand } from "@homelab/mira/data/browserConsole";
import { readMiraBrowserLive } from "@homelab/mira/data/browserLive";
import { requireComputerDevice } from "@homelab/mira/data/computerAuthority";
import { type MiraContext, MiraFailure } from "@homelab/mira/data/context";
import type { SQL, TransactionSQL } from "bun";
import type * as v from "valibot";

import type { OperationPrincipal } from "../automation/authentication";
import { OperationFailure } from "../operations/errors";

export interface BrowserNavigationProof {
    sessionKey: string;
    expiresAt: number;
    verify: (fresh?: boolean) => Promise<OperationPrincipal>;
}
type Command = v.InferOutput<typeof miraBrowserHumanCommandSchema>;
type Result = v.InferOutput<typeof desktopBrowserNavigationResultSchema>;
type Scope = {
    owner: string;
    accessId: string;
    epoch: string;
    processId: string;
    connectionId: string;
};
type Pending = {
    id: string;
    action:
        | Extract<Command["operation"], { method: "tabs" }>["input"]["action"]
        | "foreground";
    destination: string | null;
    execute: (guard: () => void) => Promise<void>;
    requester: BrowserNavigationProof;
    participants: Set<string>;
    committing: boolean;
    finished: AbortController;
    deadline: number;
    timer: ReturnType<typeof setTimeout>;
};
type Window = {
    scope: Scope;
    original: BrowserNavigationProof;
    participants: Map<string, number>;
    confirmation?: {
        verifier: BrowserNavigationProof;
        participants: Set<string>;
        until: number;
    };
    pending?: Pending;
};
const presenceMs = 90_000;
const confirmationMs = 5 * 60_000;
function present(entry: Window, proof: BrowserNavigationProof) {
    const now = Date.now();
    for (const [key, until] of entry.participants)
        if (until <= now) entry.participants.delete(key);
    if (entry.participants.size < 12 || entry.participants.has(proof.sessionKey))
        entry.participants.set(
            proof.sessionKey,
            Math.min(proof.expiresAt, now + presenceMs)
        );
}
const unavailable = (message = "This browser verification has ended.") =>
    new OperationFailure("PRECONDITION_FAILED", message);

function sameWindow(entry: Window | undefined, scope: Scope): entry is Window {
    return (
        entry !== undefined &&
        entry.scope.owner === scope.owner &&
        entry.scope.epoch === scope.epoch &&
        entry.scope.processId === scope.processId &&
        entry.scope.connectionId === scope.connectionId
    );
}

async function sameHuman(proof: BrowserNavigationProof, owner: string, fresh = true) {
    if (proof.expiresAt <= Date.now())
        throw unavailable("The dashboard sign-in expired.");
    try {
        const principal = await proof.verify(fresh);
        if (principal.kind !== "human" || principal.id !== owner)
            throw unavailable("The signed-in account changed.");
        return true;
    } catch (error) {
        if (
            fresh &&
            error instanceof OperationFailure &&
            error.message === "STEP_UP_REQUIRED"
        )
            return false;
        throw error;
    }
}

/** Authorize browser controls across the dashboard and its paired Windows window. */
export class DesktopBrowserNavigation {
    private readonly windows = new Map<string, Window>();
    // Dashboard sessions can outlive the maximum delay supported by setTimeout.
    // Every operation checks the exact expiry. This only releases unused references.
    private readonly cleanup = setInterval(() => {
        const now = Date.now();
        for (const [id, entry] of this.windows) {
            if (entry.original.expiresAt <= now) {
                this.clear(entry);
                this.windows.delete(id);
            } else if (entry.confirmation && entry.confirmation.until <= now)
                delete entry.confirmation;
        }
    }, 60_000).unref();

    private clear(entry: Window) {
        if (entry.pending) {
            clearTimeout(entry.pending.timer);
            entry.pending.finished.abort();
        }
        delete entry.pending;
    }
    /** Bind the original authenticated session to a live grant and exact Windows connection. */
    bind(scope: Scope, proof: BrowserNavigationProof) {
        const old = this.windows.get(scope.accessId);
        if (sameWindow(old, scope)) {
            present(old, proof);
            return;
        }
        if (old) this.clear(old);
        const entry: Window = { scope, original: proof, participants: new Map() };
        present(entry, proof);
        this.windows.set(scope.accessId, entry);
    }
    /** Release the operator's session when this browser stops or returns to Mira.
     * @param owner - Signed-in operator who completed the control change.
     * @param accessId - Exact browser grant being closed or returned.
     * @param epoch - Previous operator generation after a handover, to preserve a later takeover.
     */
    release(owner: string, accessId: string, epoch?: string) {
        const entry = this.windows.get(accessId);
        if (
            !entry ||
            entry.scope.owner !== owner ||
            (epoch && epoch !== entry.scope.epoch)
        )
            return;
        this.clear(entry);
        this.windows.delete(accessId);
    }
    /** Check central account freshness for this exact grant, device and originating login.
     * @returns Whether this login or its explicitly confirming peer is still freshly verified.
     */
    async verified(
        scope: Scope,
        proof: BrowserNavigationProof,
        action: "navigation" | "download" = "navigation"
    ) {
        const entry = this.windows.get(scope.accessId);
        if (sameWindow(entry, scope) && entry.original.sessionKey !== proof.sessionKey)
            await sameHuman(entry.original, scope.owner, false);
        if (await sameHuman(proof, scope.owner)) return true;
        if (!sameWindow(entry, scope)) return false;
        if (action === "download" && entry.original.sessionKey !== proof.sessionKey)
            return false;
        const receipt = entry.confirmation;
        if (
            !receipt ||
            receipt.until <= Date.now() ||
            !receipt.participants.has(proof.sessionKey)
        )
            return false;
        await sameHuman(proof, scope.owner, false);
        try {
            return await sameHuman(receipt.verifier, scope.owner);
        } catch {
            if (entry.confirmation === receipt) delete entry.confirmation;
            return false;
        }
    }
    private async live(mira: MiraContext, entry: Window) {
        const { accessId, epoch, owner, connectionId, processId } = entry.scope;
        const live = await readMiraBrowserLive(mira, { owner, accessId, epoch });
        if (
            !live.control ||
            live.desktopConnectionId !== connectionId ||
            live.processId !== processId ||
            this.windows.get(accessId) !== entry
        )
            throw unavailable("The browser's controller or paired connection changed.");
    }
    // The account lock held by the command transaction serializes revoke, control changes and dispatch.
    private async enqueue(
        mira: MiraContext,
        entry: Window,
        command: Command,
        check?: () => void
    ) {
        await enqueueMiraBrowserHumanCommand(
            mira,
            command,
            async (query: TransactionSQL) => {
                const { owner, accessId, connectionId, processId } = entry.scope;
                const [record] = await query<
                    { id: string }[]
                >`SELECT p.id FROM mira_browser_processes p JOIN mira_computers c
                ON c.connection_id=p.desktop_connection_id AND c.owner=${owner}
                WHERE p.id=${processId} AND p.access_id=${accessId} AND p.desktop_connection_id=${connectionId}
                AND p.state='active' AND p.phase='created' AND p.lease_expires_at>clock_timestamp()
                AND c.state='paired' AND c.expires_at>clock_timestamp() AND c.connection_expires_at>clock_timestamp() FOR SHARE OF p,c`;
                if (!record)
                    throw unavailable(
                        "The paired PC is no longer connected to this browser."
                    );
                if (this.windows.get(accessId) !== entry)
                    throw unavailable(
                        "Another operator session took control of this browser."
                    );
                if (entry.original.expiresAt <= Date.now())
                    throw unavailable("The dashboard sign-in expired.");
                check?.();
            }
        );
    }
    private async operate(
        mira: MiraContext,
        entry: Window,
        command: Command,
        requester: BrowserNavigationProof,
        check?: () => void
    ): Promise<Result> {
        await this.live(mira, entry);
        const verified = await this.verified(entry.scope, requester);
        check?.();
        if (this.windows.get(command.id) !== entry)
            throw unavailable("Another operator session took control of this browser.");
        const pending = entry.pending;
        if (pending) return { status: "verify", challengeId: pending.id };
        if (verified) {
            await this.enqueue(mira, entry, command, check);
            return { status: "accepted" };
        }
        if (command.operation.method !== "tabs") throw unavailable();
        const input = command.operation.input;
        const url = "url" in input && input.url ? new URL(input.url).origin : null;
        return this.request(entry, requester, input.action, url, (guard) =>
            this.enqueue(mira, entry, command, guard)
        );
    }
    private request(
        entry: Window,
        requester: BrowserNavigationProof,
        action: Pending["action"],
        destination: string | null,
        execute: Pending["execute"]
    ): Result {
        if (entry.pending) return { status: "verify", challengeId: entry.pending.id };
        const id = crypto.randomUUID();
        const timer = setTimeout(() => {
            if (entry.pending?.id === id) this.clear(entry);
        }, 120_000);
        timer.unref();
        present(entry, requester);
        // A dashboard that was asleep can still acknowledge this open prompt before confirmation.
        const participants = new Set([
            entry.original.sessionKey,
            requester.sessionKey,
            ...entry.participants.keys(),
        ]);
        entry.pending = {
            id,
            action,
            destination,
            execute,
            requester,
            participants,
            committing: false,
            finished: new AbortController(),
            deadline: Date.now() + 120_000,
            timer,
        };
        return { status: "verify", challengeId: id };
    }
    /** Request foreground presentation using the same explicit operator confirmation as tab navigation.
     * @returns An opaque shared prompt, or null if this exact operation is already authorized.
     */
    async foreground(
        mira: MiraContext,
        scope: Scope,
        proof: BrowserNavigationProof,
        open: () => Promise<void>
    ) {
        await sameHuman(proof, scope.owner, false);
        this.bind(scope, proof);
        const entry = this.windows.get(scope.accessId)!;
        await this.live(mira, entry);
        const fresh = await this.verified(scope, proof);
        if (this.windows.get(scope.accessId) !== entry) throw unavailable();
        if (entry.pending) return entry.pending.id;
        if (fresh) return null;
        const receipt = this.request(entry, proof, "foreground", null, async (guard) => {
            await this.live(mira, entry);
            guard();
            await open();
        });
        return receipt.status === "verify" ? receipt.challengeId : null;
    }
    /** Queue an operator's local tab command or return a single shared pending challenge.
     * @returns The receipt presented by the fixed controls of the paired app.
     */
    async submit(
        client: SQL,
        token: string,
        request: v.InferOutput<typeof desktopBrowserDeviceNavigationSchema>,
        signal: AbortSignal
    ): Promise<Result> {
        signal.throwIfAborted();
        const device = await client.begin((query) =>
            requireComputerDevice(query, token, request.connectionId)
        );
        const entry = this.windows.get(request.accessId);
        if (
            !entry ||
            entry.scope.owner !== device.owner ||
            entry.scope.epoch !== request.epoch ||
            entry.scope.connectionId !== request.connectionId
        )
            return { status: "unavailable" };
        return this.operate(
            { client, owner: device.owner, actor: `human:${device.owner}` },
            entry,
            {
                id: request.accessId,
                epoch: request.epoch,
                commandId: request.commandId,
                operation: { method: "tabs", input: request.command },
            },
            entry.original,
            () => signal.throwIfAborted()
        );
    }
    /** Use the same verification when the original dashboard initiates a tab command.
     * @returns A receipt for a paired window, or null to use the ordinary dashboard policy.
     */
    async dashboard(
        mira: MiraContext,
        command: Command,
        proof: BrowserNavigationProof
    ): Promise<Result | null> {
        if (command.operation.method !== "tabs") return null;
        let entry = this.windows.get(command.id);
        if (!entry || entry.scope.epoch !== command.epoch) {
            const live = await readMiraBrowserLive(mira, {
                owner: mira.owner,
                accessId: command.id,
                epoch: command.epoch,
            }).catch((error: unknown) => {
                if (error instanceof MiraFailure && error.code === "PRECONDITION_FAILED")
                    return null;
                throw error;
            });
            if (!live?.desktopConnectionId || !live.control) return null;
            await sameHuman(proof, mira.owner, false);
            this.bind(
                {
                    owner: mira.owner,
                    accessId: command.id,
                    epoch: command.epoch,
                    processId: live.processId,
                    connectionId: live.desktopConnectionId,
                },
                proof
            );
            entry = this.windows.get(command.id);
        }
        if (!entry || entry.scope.owner !== mira.owner) return null;
        return this.operate(mira, entry, command, proof);
    }
    /** Mark presence in this human-controlled browser and mirror its pending prompt.
     * @param owner - Signed-in operator.
     * @param accessId - Browser grant selected in chat.
     * @param epoch - The current control generation.
     * @param proof - Current authenticated dashboard login after the console permission check.
     * @returns An opaque identifier, limited to this operator, login and control generation.
     */
    async pending(
        owner: string,
        accessId: string,
        epoch: string,
        proof: () => Promise<BrowserNavigationProof>
    ) {
        const entry = this.windows.get(accessId);
        if (!entry || entry.scope.owner !== owner || entry.scope.epoch !== epoch)
            return null;
        const current = await proof();
        present(entry, current);
        if (
            entry.pending &&
            !entry.pending.committing &&
            entry.participants.has(current.sessionKey) &&
            entry.pending.participants.size < 14
        )
            entry.pending.participants.add(current.sessionKey);
        return entry.pending?.id ?? null;
    }
    /** Mirror a challenge to the exact paired browser process without granting it an account credential.
     * @param owner - Authenticated owner from the private companion receiver.
     * @param accessId - Browser instance reported by the device.
     * @param connectionId - Authenticated pairing generation.
     * @returns The pending prompt for this connection or null when its dialog should close.
     */
    devicePrompt(owner: string, accessId: string, connectionId: string) {
        const entry = this.windows.get(accessId);
        if (
            !entry ||
            entry.scope.owner !== owner ||
            entry.scope.connectionId !== connectionId
        )
            return null;
        return entry.pending ? { epoch: entry.scope.epoch, id: entry.pending.id } : null;
    }
    private challenge(owner: string, id: string) {
        for (const entry of this.windows.values()) {
            if (
                entry.scope.owner === owner &&
                entry.pending?.id === id &&
                entry.pending.deadline > Date.now()
            )
                return { entry, pending: entry.pending };
        }
        return null;
    }
    /** Read a prompt for a specific active grant already returned by the owner's run listing.
     * @param owner - Signed-in account allowed to read the run.
     * @param id - Browser grant belonging to that run.
     * @returns Only the identifier of its unexpired prompt.
     */
    promptForGrant(owner: string, id: string) {
        const entry = this.windows.get(id);
        return entry?.scope.owner === owner &&
            entry.pending &&
            entry.pending.deadline > Date.now()
            ? entry.pending.id
            : null;
    }
    /** Wait briefly for a visible prompt to change; ownership and liveness are rechecked by inspection.
     * @param owner - Currently authenticated human account.
     * @param id - Exact, pending confirmation.
     * @param signal - Ends the wait if the client disconnects.
     * @returns Completion after a decision, timeout or client disconnect.
     */
    async waitForCompletion(owner: string, id: string, signal: AbortSignal | undefined) {
        const pending = this.challenge(owner, id)?.pending;
        if (!pending || signal?.aborted) return;
        const stop = AbortSignal.any([
            pending.finished.signal,
            AbortSignal.timeout(7000),
            ...(signal ? [signal] : []),
        ]);
        await new Promise<void>((resolve) => {
            stop.addEventListener("abort", () => resolve(), { once: true });
        });
    }
    private async active(mira: MiraContext, entry: Window, pending: Pending) {
        try {
            await this.live(mira, entry);
            await sameHuman(entry.original, mira.owner, false);
            if (pending.requester.sessionKey !== entry.original.sessionKey)
                await sameHuman(pending.requester, mira.owner, false);
            return entry.pending === pending;
        } catch (error) {
            if (!(error instanceof MiraFailure || error instanceof OperationFailure))
                throw error;
            if (entry.pending === pending) this.clear(entry);
            return false;
        }
    }
    /** Show the operation to the signed-in operator in the verification dialog.
     * @returns A scoped action description while the grant and original session are still live.
     */
    async inspect(mira: MiraContext, id: string, proof: BrowserNavigationProof) {
        const match = this.challenge(mira.owner, id);
        if (!match || !(await this.active(mira, match.entry, match.pending))) return null;
        const fresh = await sameHuman(proof, mira.owner);
        if (match.entry.pending !== match.pending) return null;
        const { pending } = match;
        if (!pending.committing && pending.participants.size < 14)
            pending.participants.add(proof.sessionKey);
        return {
            action: pending.action,
            destination: pending.destination,
            fresh,
        };
    }
    /** Complete or cancel exactly one pending command regardless of which trusted dialog acts first.
     * @returns Whether an action was pending when the operator responded.
     */
    async resolve(
        mira: MiraContext,
        id: string,
        approve: boolean,
        proof: BrowserNavigationProof
    ) {
        const match = this.challenge(mira.owner, id);
        if (!match) return false;
        const { entry, pending } = match;
        if (pending.committing) return false;
        if (!approve) {
            await sameHuman(proof, mira.owner, false);
            if (entry.pending !== pending || pending.committing) return false;
            this.clear(entry);
            return true;
        }
        if (!(await this.active(mira, entry, pending))) return false;
        if (!(await sameHuman(proof, mira.owner)))
            throw new OperationFailure("PRECONDITION_FAILED", "STEP_UP_REQUIRED");
        if (entry.pending !== pending || pending.committing) return false;
        pending.committing = true;
        try {
            await pending.execute(() => {
                if (
                    entry.pending !== pending ||
                    Date.now() >= pending.deadline ||
                    Math.min(proof.expiresAt, pending.requester.expiresAt) <= Date.now()
                )
                    throw unavailable();
            });
            if (entry.pending !== pending) return true;
            pending.participants.add(proof.sessionKey);
            entry.confirmation = {
                verifier: proof,
                participants: pending.participants,
                until: Math.min(proof.expiresAt, Date.now() + confirmationMs),
            };
            this.clear(entry);
        } catch (error) {
            // A failed native reply can follow a completed foreground action. Never dispatch it twice.
            if (pending.action === "foreground" && entry.pending === pending)
                this.clear(entry);
            throw error;
        } finally {
            pending.committing = false;
        }
        return true;
    }
    /** Release all session verifiers and pending commands on listener shutdown. */
    close() {
        clearInterval(this.cleanup);
        for (const entry of this.windows.values()) this.clear(entry);
        this.windows.clear();
    }
}
