import { setTimeout as delay } from "node:timers/promises";

import {
    type DesktopBrowserDispatch,
    type DesktopBrowserPoll,
    desktopBrowserProtocol,
} from "@homelab/contracts/miraDesktopBrowserDevice";
import * as v from "valibot";

type Body = { method: string; params: unknown };
const bodySchema = v.strictObject({ method: v.string(), params: v.unknown() });
type Pending = {
    id: string;
    body: Body;
    sent: boolean;
    reply: ReturnType<typeof Promise.withResolvers<unknown>>;
};
interface Device {
    owner: string;
    deviceId: string;
    connectionId: string;
    seen: number;
    ready: boolean;
    wake?: () => void;
    session?: DesktopBrowserLink;
}
const unavailable = () => new Error("The Windows browser connection ended.");

/** One browser session on exactly one paired connection. Commands are never replayed. */
export class DesktopBrowserLink {
    readonly signal: AbortSignal;
    private readonly stopped = new AbortController();
    private pending: Pending | undefined;
    private tail: Promise<unknown> = Promise.resolve();
    private human = false;
    private initialized = false;
    private synchronizing = false;
    private queued = 0;
    private preview:
        | { epoch: string | null; token: string | null; result: Promise<unknown> }
        | undefined;

    readonly accessId: string;
    readonly device: Device;
    /** Bind an access grant to the device connection that reserved it.
     * @param accessId - Browser access identity.
     * @param device - Ready authenticated device.
     */
    constructor(accessId: string, device: Device) {
        this.accessId = accessId;
        this.device = device;
        this.signal = this.stopped.signal;
    }

    /** Bind a single device poll to the outstanding request and take its next command.
     * @param poll - Authenticated device state and optional one-use reply.
     * @returns A command only on its first dispatch.
     */
    exchange(poll: DesktopBrowserPoll): DesktopBrowserDispatch | undefined {
        if (
            (poll.sessionId !== null && poll.sessionId !== this.accessId) ||
            !poll.ready
        ) {
            this.retire();
            return { kind: "close" };
        }
        const pending = this.pending;
        if (poll.reply) {
            if (
                !pending?.sent ||
                poll.sessionId !== this.accessId ||
                poll.reply.id !== pending.id
            ) {
                this.retire();
                return { kind: "close" };
            }
            this.pending = undefined;
            if (poll.reply.ok) pending.reply.resolve(poll.reply.result);
            else pending.reply.reject(unavailable());
        } else if (pending && !pending.sent) {
            if (!poll.sessionId && pending.body.method !== "initialize") {
                this.retire();
                return { kind: "close" };
            }
            pending.sent = true;
            return {
                kind: "work",
                sessionId: this.accessId,
                id: pending.id,
                body: pending.body,
            };
        } else if (pending?.sent) {
            this.retire();
            return { kind: "close" };
        }
        return undefined;
    }

    private async send(body: Body, signal: AbortSignal) {
        signal.throwIfAborted();
        this.signal.throwIfAborted();
        const reply = Promise.withResolvers<unknown>();
        this.pending = { id: crypto.randomUUID(), body, sent: false, reply };
        const stop = () => this.retire();
        signal.addEventListener("abort", stop, { once: true });
        this.device.wake?.();
        try {
            return await reply.promise;
        } finally {
            signal.removeEventListener("abort", stop);
        }
    }

    /** Join an identical in-flight preview for this exact device connection. No frame is cached.
     * @param epoch - Authorized controller generation.
     * @param token - Last frame painted by this viewer.
     * @param dispatch - Capture a new frame after checking authority at dispatch.
     * @returns The device reply; each viewer rechecks access before delivering it.
     */
    capture(
        epoch: string | null,
        token: string | null,
        dispatch: () => Promise<unknown>
    ) {
        const current = this.preview;
        if (current && current.epoch === epoch && current.token === token)
            return current.result;
        const result = dispatch().finally(() => {
            if (this.preview?.result === result) this.preview = undefined;
        });
        this.preview = { epoch, token, result };
        return result;
    }

    /** Serialize worker and operator operations. Authority is sampled again at the head of the queue.
     * @param input - Trusted worker command or validated operator viewport operation.
     * @param operation - Original command lifetime.
     * @param authority - Recheck and return whether the operator currently owns control.
     * @param timeoutMs - Maximum execution time once dispatched.
     * @param guard - Hold the controller handover fence only while this command is dispatched.
     * @returns The device response, validated by the caller against the operation contract.
     */
    request(
        input: unknown,
        operation: AbortSignal,
        authority: () => Promise<boolean>,
        timeoutMs = 10_000,
        guard?: (dispatch: () => Promise<unknown>) => Promise<unknown>
    ): Promise<unknown> {
        const body = v.parse(bodySchema, input);
        if (this.queued >= 8) return Promise.reject(new Error("The browser is busy."));
        this.queued++;
        const dispatch = async () => {
            operation.throwIfAborted();
            this.signal.throwIfAborted();
            const human = await authority();
            const signal = AbortSignal.any([
                operation,
                this.signal,
                AbortSignal.timeout(timeoutMs),
            ]);
            if (body.method !== "initialize" && human !== this.human) {
                await this.send({ method: "control", params: { human } }, signal);
                this.human = human;
            }
            if (body.method === "synchronize") return null;
            const result = await this.send(body, signal);
            if (body.method === "initialize") this.initialized = true;
            return result;
        };
        const run = this.tail.then(() => (guard ? guard(dispatch) : dispatch()));
        this.tail = run.then(
            () => null,
            () => null
        );
        return run.finally(() => {
            this.queued--;
        });
    }

    /** Keep native human-input eligibility in sync even when nobody is viewing the pane.
     * @param human - Most recently observed controller from the database.
     * @param authority - Read the effective controller again before dispatch.
     */
    synchronizeControl(human: boolean, authority: () => Promise<boolean>) {
        if (
            !this.initialized ||
            human === this.human ||
            this.synchronizing ||
            this.signal.aborted
        )
            return;
        this.synchronizing = true;
        void this.request({ method: "synchronize", params: {} }, this.signal, authority)
            .catch(() => this.retire())
            .finally(() => {
                this.synchronizing = false;
            });
    }

    /** Fence the remote browser, cancel outstanding work and wake the device to close its local window. */
    retire() {
        if (this.signal.aborted) return;
        this.stopped.abort();
        this.pending?.reply.reject(unavailable());
        this.pending = undefined;
        this.device.ready = false;
        if (this.device.session === this) delete this.device.session;
        this.device.wake?.();
    }
}

/** Paired device presence and in-memory delivery for this browser host. */
export class DesktopBrowserRelay {
    private readonly devices = new Map<string, Device>();

    /** Reserve a ready, unambiguous PC belonging to the requesting owner.
     * @param owner - Account from the verified manual browser grant.
     * @param accessId - One browser access grant.
     * @returns A session tied to this exact device connection, or null for server fallback.
     */
    reserve(owner: string, accessId: string) {
        const devices = [...this.devices.values()].filter(
            (d) =>
                d.owner === owner &&
                d.ready &&
                !d.session &&
                performance.now() - d.seen < 6000
        );
        if (devices.length !== 1) return null;
        const device = devices[0]!;
        const link = new DesktopBrowserLink(accessId, device);
        device.session = link;
        return link;
    }

    /** Look up the exact live session for an already authorized viewer.
     * @param owner - Verified account.
     * @param accessId - Browser being viewed.
     * @returns The running PC session or undefined during disconnection.
     */
    session(owner: string, accessId: string) {
        return [...this.devices.values()].find(
            (d) => d.owner === owner && d.session?.accessId === accessId
        )?.session;
    }

    /** Expire disconnected devices and stop any sessions before releasing their routing.
     * @param all - Retire every device during shutdown.
     */
    expire(all = false) {
        for (const [id, device] of this.devices) {
            if (!all && performance.now() - device.seen < 15_000) continue;
            device.session?.retire();
            device.wake?.();
            this.devices.delete(id);
        }
    }

    /** Receive authenticated device state; hold at most one short poll per connection.
     * @param identity - Credential-verified account and computer.
     * @param poll - Bounded device request.
     * @param signal - Private receiver lifetime.
     * @returns One command, idle status or a fence for an orphaned browser.
     */
    async poll(
        identity: { owner: string; deviceId: string },
        poll: DesktopBrowserPoll,
        signal: AbortSignal
    ): Promise<DesktopBrowserDispatch> {
        let device = this.devices.get(poll.connectionId);
        if (!device) {
            for (const [key, old] of this.devices) {
                if (old.deviceId === identity.deviceId) {
                    old.session?.retire();
                    old.wake?.();
                    this.devices.delete(key);
                }
            }
            device = {
                ...identity,
                connectionId: poll.connectionId,
                ready: false,
                seen: performance.now(),
            };
            this.devices.set(poll.connectionId, device);
        }
        if (
            device.owner !== identity.owner ||
            device.deviceId !== identity.deviceId ||
            device.wake
        )
            throw unavailable();
        device.seen = performance.now();
        // Previous companions can still finish a close handshake while they await an app update.
        if (poll.protocol !== desktopBrowserProtocol) device.session?.retire();
        device.ready =
            poll.protocol === desktopBrowserProtocol &&
            poll.ready &&
            (poll.sessionId === null || device.session?.accessId === poll.sessionId);
        if (!device.session && (poll.sessionId || poll.reply)) return { kind: "close" };
        const immediate = device.session?.exchange(poll);
        if (immediate) return immediate;
        const wake = Promise.withResolvers<void>();
        const deadline = new AbortController();
        device.wake = wake.resolve;
        try {
            await Promise.race([
                wake.promise,
                delay(3000, undefined, {
                    signal: AbortSignal.any([deadline.signal, signal]),
                }),
            ]);
        } finally {
            delete device.wake;
            deadline.abort();
        }
        if (!device.session && poll.sessionId) return { kind: "close" };
        return (
            device.session?.exchange({ ...poll, reply: undefined }) ?? { kind: "idle" }
        );
    }
}
