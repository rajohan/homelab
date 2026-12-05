import * as v from "valibot";

import type { HttpContracts } from "./generated/http";
import {
    checkOidcInteractionInput,
    checkOidcInteractionOutput,
} from "./generated/httpValidators.js";

export type OidcInteraction = HttpContracts["oidcInteraction"]["output"];
export type OidcConsent = Extract<OidcInteraction, { consent: object }>["consent"];
export type OidcConsentDecision = Extract<
    HttpContracts["oidcInteraction"]["input"],
    { decision: string }
>;

export const oidcInteractionSchema = v.custom<OidcInteraction>(
    checkOidcInteractionOutput
);
export const oidcConsentSchema = v.custom<OidcConsent>((consent) =>
    checkOidcInteractionOutput({ consent })
);
export const oidcConsentDecisionSchema = v.custom<OidcConsentDecision>(
    (input) => checkOidcInteractionInput(input) && "decision" in input
);

export const oidcScopeDescriptions: Readonly<Record<string, string>> = {
    openid: "Identify your Homelab account",
    profile: "Read your name and username",
    email: "Read your email address and verification status",
    groups: "Read your access groups",
    account: "Manage your account security and sessions",
    offline_access:
        "Maintain access using a refresh token until the grant expires or is revoked",
};
