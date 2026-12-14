import { type IdentityClient, IdentityError } from "@homelab/ui/identity/client";

/**
 * Send a browser operation whose endpoint reserves HTTP 412 for step-up.
 * @param identity - Session that owns the operation and shared verification.
 * @param request - Send once, or once more after a verified pre-action refusal.
 * @param lifetime - Cancel both this request and its pending verification on dismissal.
 * @returns The response for the caller to validate against its own contract.
 */
export function verifiedBrowserRequest(
    identity: IdentityClient,
    request: (signal: AbortSignal) => Promise<Response>,
    lifetime?: AbortSignal
) {
    return identity.verifiedOperation(
        async (active) => {
            const signal = lifetime ? AbortSignal.any([active, lifetime]) : active;
            signal.throwIfAborted();
            const response = await request(signal);
            if (response.status === 412)
                throw new IdentityError(
                    "STEP_UP_REQUIRED",
                    412,
                    "Confirm your identity to continue."
                );
            return response;
        },
        (error) => error instanceof IdentityError && error.code === "STEP_UP_REQUIRED",
        lifetime
    );
}
