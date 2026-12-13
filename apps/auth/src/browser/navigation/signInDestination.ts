import type {
    OidcConsent,
    OidcConsentDecision,
    OidcInteraction,
} from "@homelab/contracts";
import {
    authSsoComplete,
    oidcInteraction,
} from "@homelab/contracts/generated/httpValidators";
import { type IdentityClient, IdentityError } from "@homelab/ui/identity/client";

import { claimSignInRestart, restartSignIn } from "./restartSignIn";

function resumeAddress(address: URL, redirect: string): string {
    const target = new URL(redirect, address.origin);
    if (target.origin !== address.origin)
        throw new Error("Invalid authorization return address.");
    return target.href;
}

/**
 * Complete the pending SSO or OIDC handoff and validate its return destination.
 * @param client - The authenticated browser identity client.
 * @param address - The current sign-in URL containing handoff parameters.
 * @returns A validated destination or the consent details awaiting an explicit decision.
 * @throws {Error} The server returns an unexpected or unsafe redirect destination.
 */
export async function signInDestination(
    client: IdentityClient,
    address: URL
): Promise<string | OidcConsent> {
    if (address.pathname === "/sso") {
        const target = address.searchParams.get("target");
        const nonce = address.searchParams.get("nonce");
        if (!target || !nonce) throw new Error("Invalid return address.");
        const result = await client.request(authSsoComplete, { target, nonce });
        const destination = new URL(result.redirect);
        if (
            destination.origin !== new URL(target).origin ||
            destination.pathname !== "/.homelab/sso/callback"
        )
            throw new Error("Invalid return address.");
        return destination.href;
    } else if (address.searchParams.has("interaction")) {
        let result: OidcInteraction;
        try {
            result = await client.request(oidcInteraction, {});
        } catch (error) {
            if (
                error instanceof IdentityError &&
                error.code === "INTERACTION_EXPIRED" &&
                claimSignInRestart()
            )
                return restartSignIn(client, address);
            throw error;
        }
        if ("consent" in result) return result.consent;
        return resumeAddress(address, result.redirect);
    } else return new URL("/account", address).href;
}

/**
 * Submit the displayed interaction's decision and validate the provider's local resume address.
 * @param client - The signed-in browser's authenticated transport.
 * @param address - The auth page's origin.
 * @param consent - The exact interaction/account shown on the consent page.
 * @param decision - The user's explicit approve or deny action.
 * @returns The same-origin provider resume URL; external client redirects remain provider-owned.
 * @throws {Error} The response is not a valid local continuation.
 */
export async function submitOidcConsent(
    client: IdentityClient,
    address: URL,
    consent: OidcConsent,
    decision: OidcConsentDecision["decision"]
): Promise<string> {
    const result = await client.request(oidcInteraction, {
        interactionId: consent.interactionId,
        accountId: consent.accountId,
        decision,
    });
    if (!("redirect" in result)) throw new Error("Consent was not completed.");
    return resumeAddress(address, result.redirect);
}
