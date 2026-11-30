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
    childId: string;
    childSession?: string;
    committing: boolean;
    finished: AbortController;
    deadline: number;
    timer: ReturnType<typeof setTimeout>;
};
type Window = {
    scope: Scope;
    original: BrowserNavigationProof;
    attached: boolean;
    deviceLease: ReturnType<typeof setTimeout>;
    confirmation?: {
        verifier: BrowserNavigationProof;
        until: number;
    };
    pending?: Pending;
};
const confirmationMs = 5 * 60_000;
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
    private clear(entry: Window) {
        if (entry.pending) {
            clearTimeout(entry.pending.timer);
            entry.pending.finished.abort();
        }
        delete entry.pending;
    }
    // Only an explicit Open on PC can associate a login with the detached window.
    private opener(scope: Scope, proof: BrowserNavigationProof): Window {
        const old = this.windows.get(scope.accessId);
        if (sameWindow(old, scope) && old.original.sessionKey === proof.sessionKey)
            return old;
        if (old?.pending?.committing)
            throw unavailable("A browser action is being confirmed.");
        if (old) this.release(old.scope.owner, scope.accessId);
        // A live companion polls while its process exists. Sleeping or disconnected
        // browsers stop renewing this binding, even if their last close reply was lost.
        const deviceLease = setTimeout(
            () => this.release(scope.owner, scope.accessId, scope.epoch),
            120_000
        ).unref();
        const entry = { scope, original: proof, attached: false, deviceLease };
        this.windows.set(scope.accessId, entry);
        return entry;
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
        clearTimeout(entry.deviceLease);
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
        if (await sameHuman(proof, scope.owner)) return true;
        if (
            !sameWindow(entry, scope) ||
            !entry.attached ||
            entry.original.sessionKey !== proof.sessionKey ||
            action === "download"
        )
            return false;
        const receipt = entry.confirmation;
        if (!receipt || receipt.until <= Date.now()) return false;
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
        return this.request(entry, input.action, url, (guard) =>
            this.enqueue(mira, entry, command, guard)
        );
    }
    private request(
        entry: Window,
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
        entry.pending = {
            id,
            childId: crypto.randomUUID(),
            action,
            destination,
            execute,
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
        const current = this.windows.get(scope.accessId);
        // A second dashboard must verify in its own login before replacing the opener.
        if (
            (!sameWindow(current, scope) ||
                current.original.sessionKey !== proof.sessionKey) &&
            !(await sameHuman(proof, scope.owner))
        )
            throw new OperationFailure("PRECONDITION_FAILED", "STEP_UP_REQUIRED");
        const entry = this.opener(scope, proof);
        await this.live(mira, entry);
        const fresh = await this.verified(scope, proof);
        if (this.windows.get(scope.accessId) !== entry) throw unavailable();
        if (entry.pending) return entry.pending.id;
        if (fresh) {
            await open();
            if (this.windows.get(scope.accessId) !== entry) throw unavailable();
            entry.attached = true;
            return null;
        }
        const receipt = this.request(entry, "foreground", null, async (guard) => {
            await this.live(mira, entry);
            guard();
            await open();
            guard();
            entry.attached = true;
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
            !entry?.attached ||
            entry.scope.owner !== device.owner ||
            entry.scope.epoch !== request.epoch ||
            entry.scope.connectionId !== request.connectionId
        )
            return { status: "unavailable" };
        const result = await this.operate(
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
        if (result.status !== "verify") return result;
        return entry.pending?.id === result.challengeId
            ? { status: "verify", challengeId: entry.pending.childId }
            : { status: "unavailable" };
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
        const entry = this.windows.get(command.id);
        if (
            !entry?.attached ||
            entry.scope.epoch !== command.epoch ||
            entry.scope.owner !== mira.owner ||
            entry.original.sessionKey !== proof.sessionKey
        )
            return null;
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
        epoch: string | null,
        proof: () => Promise<BrowserNavigationProof>
    ) {
        const entry = this.windows.get(accessId);
        if (
            !entry ||
            entry.scope.owner !== owner ||
            (epoch && entry.scope.epoch !== epoch)
        )
            return null;
        if (!entry.pending) return null;
        const current = await proof();
        return entry.original.sessionKey === current.sessionKey
            ? (entry.pending?.id ?? null)
            : null;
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
        if (entry.original.expiresAt <= Date.now()) {
            this.release(owner, accessId);
            return null;
        }
        entry.deviceLease.refresh();
        return entry.attached && entry.pending
            ? { epoch: entry.scope.epoch, id: entry.pending.childId }
            : null;
    }
    private challenge(owner: string, id: string, proof: BrowserNavigationProof) {
        for (const entry of this.windows.values()) {
            const pending = entry.pending;
            if (entry.scope.owner !== owner || !pending || pending.deadline <= Date.now())
                continue;
            if (pending.id === id && entry.original.sessionKey === proof.sessionKey)
                return { entry, pending };
            // The companion receives a separate one-use identifier on its authenticated device channel.
            if (
                entry.attached &&
                pending.childId === id &&
                (!pending.childSession || pending.childSession === proof.sessionKey)
            ) {
                pending.childSession = proof.sessionKey;
                return { entry, pending };
            }
        }
        return null;
    }
    /** Wait briefly for a visible prompt to change; ownership and liveness are rechecked by inspection.
     * @param owner - Currently authenticated human account.
     * @param id - Exact, pending confirmation.
     * @param proof - Login viewing the scoped verification.
     * @param signal - Ends the wait if the client disconnects.
     * @returns Completion after a decision, timeout or client disconnect.
     */
    async waitForCompletion(
        owner: string,
        id: string,
        proof: BrowserNavigationProof,
        signal: AbortSignal | undefined
    ) {
        const pending = this.challenge(owner, id, proof)?.pending;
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
        const match = this.challenge(mira.owner, id, proof);
        if (!match || !(await this.active(mira, match.entry, match.pending))) return null;
        const fresh = await sameHuman(proof, mira.owner);
        if (match.entry.pending !== match.pending) return null;
        const { pending } = match;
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
        const match = this.challenge(mira.owner, id, proof);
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
                    Math.min(proof.expiresAt, entry.original.expiresAt) <= Date.now()
                )
                    throw unavailable();
            });
            if (entry.pending !== pending) return true;
            entry.confirmation = {
                verifier: proof,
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
        for (const [id, entry] of this.windows) this.release(entry.scope.owner, id);
    }
}
