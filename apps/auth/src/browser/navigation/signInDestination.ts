import type { OidcConsent, OidcInteraction } from "@homelab/contracts";
import {
    authSsoComplete,
    oidcInteraction,
} from "@homelab/contracts/generated/httpValidators";
import { type IdentityClient, IdentityError } from "@homelab/ui/identity/client";

import { claimSignInRestart, restartSignIn } from "./restartSignIn";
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
        const destination = new URL(result.redirect, address.origin);
        if (destination.origin !== address.origin)
            throw new Error("Invalid authorization return address.");
        return destination.href;
    } else return new URL("/account", address).href;
}
