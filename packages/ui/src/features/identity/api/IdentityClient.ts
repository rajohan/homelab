import { httpOperations } from "@homelab/contracts/generated/http";
import {
    authAccount,
    authActivity,
    authBeginAssertion,
    authBeginRegistration,
    authFinishAssertion,
    authFinishRegistration,
    authSession,
    checkAuthErrorOutput,
} from "@homelab/contracts/generated/httpValidators";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    startAuthentication,
    startRegistration,
    WebAuthnAbortService,
} from "@simplewebauthn/browser";

import { IdentityError } from "./IdentityError";
import type { AccountSnapshot, ActivityCategory, ActivityPage } from "./schemas";
import { VerificationCoordinator } from "./verificationCoordinator";

type RouteName = {
    [N in keyof typeof httpOperations]: (typeof httpOperations)[N] extends {
        method: "GET" | "POST";
        path: string;
    }
        ? N
        : never;
}[keyof typeof httpOperations];
type Guard<T> = (value: unknown) => value is T;
type Endpoint<I, O> = { name: RouteName; checkOutput: Guard<O> } & (
    | { checkInput: Guard<I> }
    | { checkQuery: Guard<I> }
);

export class IdentityClient {
    readonly verification = new VerificationCoordinator();
    #identity: string | undefined;
    // Bound to the cookie session and useless for signing in. The dashboard reaches Auth
    // through its own backend without a cookie, so it has none.
    #csrf: string | undefined;
    #actions = new AbortController();

    #assertActiveAction(signal: AbortSignal): void {
        if (signal.aborted)
            throw new IdentityError("CANCELLED", 0, "The request was cancelled.");
    }

    async #runCeremony<T>(signal: AbortSignal, operation: () => Promise<T>): Promise<T> {
        this.#assertActiveAction(signal);
        const cancel = WebAuthnAbortService.cancelCeremony.bind(WebAuthnAbortService);
        signal.addEventListener("abort", cancel, { once: true });
        try {
            const result = await operation();
            this.#assertActiveAction(signal);
            return result;
        } catch (error) {
            this.#assertActiveAction(signal);
            throw error;
        } finally {
            signal.removeEventListener("abort", cancel);
        }
    }

    /**
     * Abort the current action generation and close any shared verification prompt.
     */
    cancelActions(): void {
        this.#actions.abort();
        this.#actions = new AbortController();
        this.verification.cancel();
    }

    /**
     * Send a same-origin JSON request with bounded time and explicit error decoding.
     * @param operation - The generated endpoint and its runtime contract.
     * @param input - The operation’s request body or GET parameters.
     * @param signal - Optional caller cancellation signal.
     * @returns The decoded and validated response.
     */
    async request<I extends object, O>(
        operation: Endpoint<I, O>,
        input: NoInfer<I>,
        signal?: AbortSignal
    ): Promise<O> {
        const identity = this.#identity;
        try {
            return await this.#send(operation, input, signal);
        } catch (error) {
            if (!(error instanceof IdentityError) || error.code !== "CSRF_REQUIRED")
                throw error;
            // The session changed since its token was read, for example after signing
            // in. The server refused before doing anything, so one retry is safe, but
            // only for the account and session the request was made for.
            const session = await this.session();
            const current =
                (session.authenticated || session.mfaRequired || session.setupRequired) &&
                session.userId
                    ? `${session.userId}:${session.sessionId ?? "missing"}`
                    : undefined;
            if (identity && identity !== current) {
                this.bindIdentity(current);
                throw new IdentityError(
                    "SESSION_CHANGED",
                    409,
                    "Your sign-in changed in this browser. Nothing was changed. Review the account and try again."
                );
            }
            return this.#send(operation, input, signal);
        }
    }

    async #send<I extends object, O>(
        operation: Endpoint<I, O>,
        input: I,
        signal?: AbortSignal
    ): Promise<O> {
        const { method, path } = httpOperations[operation.name];
        const check =
            "checkQuery" in operation ? operation.checkQuery : operation.checkInput;
        if (!check(input))
            throw new IdentityError("INVALID_INPUT", 400, "Check the submitted fields.");
        const query = new URLSearchParams();
        if ("checkQuery" in operation) {
            for (const [key, value] of Object.entries(input)) {
                if (typeof value === "string") query.set(key, value);
            }
        }
        try {
            signal?.throwIfAborted();
            const response = await fetch(
                query.size > 0 ? path + "?" + query.toString() : path,
                {
                    method,
                    headers: {
                        "Content-Type": "application/json",
                        ...(method === "POST" && this.#csrf
                            ? { "X-Homelab-CSRF": this.#csrf }
                            : {}),
                    },
                    credentials: "same-origin",
                    cache: "no-store",
                    ...(method === "POST" ? { body: JSON.stringify(input) } : {}),
                    signal: signal
                        ? AbortSignal.any([signal, AbortSignal.timeout(20_000)])
                        : AbortSignal.timeout(20_000),
                }
            );
            // A proxy error page is not JSON. It is reported by status, not as a parse failure.
            // A cancelled, timed-out or interrupted body read keeps its own error.
            const value: unknown = await response.json().catch((error: unknown) => {
                if (!(error instanceof SyntaxError)) throw error;
            });
            if (!response.ok) {
                const decoded = checkAuthErrorOutput(value);
                if (response.status === 401) this.bindIdentity(undefined);
                throw new IdentityError(
                    decoded ? value.code : "REQUEST_FAILED",
                    response.status,
                    decoded ? value.message : "The request could not be completed."
                );
            }
            if (!operation.checkOutput(value))
                throw new IdentityError(
                    "INVALID_RESPONSE",
                    response.status,
                    "The server returned an unexpected response."
                );
            return value;
        } catch (error) {
            if (error instanceof Error && error.name === "TimeoutError")
                throw new IdentityError(
                    "TIMEOUT",
                    0,
                    "The server took too long to respond. Check your connection and try again."
                );
            if (error instanceof Error && error.name === "AbortError")
                throw new IdentityError("CANCELLED", 0, "The request was cancelled.");
            if (error instanceof TypeError)
                throw new IdentityError(
                    "NETWORK_ERROR",
                    0,
                    "Could not reach the server. Check your connection and refresh before trying again."
                );
            throw error;
        }
    }

    /**
     * Cancel pending actions when their account/session binding changes.
     * @param identity - The current account/session key, or undefined when signed out.
     */
    bindIdentity(identity: string | undefined): void {
        if (this.#identity !== identity) {
            this.cancelActions();
            this.#identity = identity;
        }
    }

    /**
     * Fetch and validate account settings, binding actions to the returned current session.
     * @returns The validated account snapshot.
     */
    async snapshot(): Promise<AccountSnapshot> {
        const snapshot = await this.request(authAccount, {});
        this.bindIdentity(
            `${snapshot.user.id}:${snapshot.sessions.find((session) => session.current)?.id ?? "missing"}`
        );
        return snapshot;
    }

    /**
     * Read a cancellable page of this account's security events.
     * @param cursor - The server-supplied continuation token, or null for the newest page.
     * @param signal - Cancellation tied to the current list query.
     * @param sort - Optional ordering of the matching account history.
     * @param category - Optional filter applied before pagination by Auth.
     * @returns Validated redacted events and the next page boundary.
     */
    async activity(
        cursor: string | null,
        signal?: AbortSignal,
        sort?: TableSort | null,
        category?: ActivityCategory
    ): Promise<ActivityPage> {
        return this.request(
            authActivity,
            {
                ...(cursor ? { cursor } : {}),
                ...(sort ? { sort: JSON.stringify(sort) } : {}),
                ...(category && { category }),
            },
            signal
        );
    }

    /**
     * Read the current central session without marking background polling as activity.
     * @returns The validated session and available verification methods.
     */
    async session() {
        const session = await this.#send(authSession, {});
        this.#csrf = session.csrfToken;
        return session;
    }

    /**
     * Run an account mutation and retry once after shared step-up if its identity is unchanged.
     * @param operation - The generated account mutation.
     * @param input - The JSON action payload.
     * @param signal - Optional cancellation tied to the caller's operation.
     * @returns The decoded action response.
     */
    async action<I extends object, O>(
        operation: Endpoint<I, O>,
        input: NoInfer<I>,
        signal?: AbortSignal
    ): Promise<O> {
        signal = AbortSignal.any([this.#actions.signal, ...(signal ? [signal] : [])]);
        const identity = this.#identity;
        try {
            return await this.request(operation, input, signal);
        } catch (error) {
            if (
                !(error instanceof IdentityError) ||
                error.code !== "STEP_UP_REQUIRED" ||
                !identity
            )
                throw error;
            const accepted = await this.verification.request(signal);
            if (!accepted || signal?.aborted || this.#identity !== identity)
                throw new IdentityError(
                    "CANCELLED",
                    0,
                    "Security verification was cancelled."
                );
            // One replay, and only after an explicit pre-mutation rejection. Network
            // errors and ambiguous outcomes are never automatically resubmitted.
            return this.request(operation, input, signal);
        }
    }

    /**
     * Retry a domain operation once after an explicit step-up rejection, bound to this identity.
     * @param operation - A cancellable operation that has not mutated before requesting proof.
     * @param requiresProof - Whether its typed failure is specifically a fresh-proof rejection.
     * @param verificationLifetime - Withdraw only this pending proof if another view already completed the action.
     * @returns The operation result after optional shared verification.
     */
    async verifiedOperation<T>(
        operation: (signal: AbortSignal) => Promise<T>,
        requiresProof: (error: unknown) => boolean,
        verificationLifetime?: AbortSignal
    ): Promise<T> {
        const identity = this.#identity;
        const signal = this.#actions.signal;
        try {
            return await operation(signal);
        } catch (error) {
            if (!identity || !requiresProof(error)) throw error;
            const pending = verificationLifetime
                ? AbortSignal.any([signal, verificationLifetime])
                : signal;
            const accepted = await this.verification.request(pending);
            if (!accepted || pending.aborted || identity !== this.#identity)
                throw new IdentityError(
                    "CANCELLED",
                    0,
                    "Security verification was cancelled."
                );
            return operation(signal);
        }
    }

    /**
     * Complete a browser WebAuthn proof bound to the current action generation.
     * @returns Completion after the server verifies the assertion.
     */
    async securityKeyProof(): Promise<void> {
        const signal = this.#actions.signal;
        const value = await this.request(authBeginAssertion, {}, signal);
        this.#assertActiveAction(signal);
        const response = await this.#runCeremony(signal, () =>
            startAuthentication({
                optionsJSON: {
                    ...value.options,
                    hints: ["security-key"],
                },
            })
        );
        await this.request(
            authFinishAssertion,
            {
                token: value.token,
                response,
            },
            signal
        );
    }

    /**
     * Register a security key without allowing a canceled ceremony to mutate the account.
     * @param label - The display name for the new authenticator.
     * @returns New recovery codes, if this enrollment creates them.
     */
    async enrollSecurityKey(label: string): Promise<string[]> {
        const signal = this.#actions.signal;
        const value = await this.action(authBeginRegistration, {}, signal);
        this.#assertActiveAction(signal);
        const response = await this.#runCeremony(signal, () =>
            startRegistration({
                optionsJSON: {
                    ...value.options,
                    hints: ["security-key"],
                },
            })
        );
        const result = await this.action(
            authFinishRegistration,
            { token: value.token, label, response },
            signal
        );
        return result.recoveryCodes;
    }
}
