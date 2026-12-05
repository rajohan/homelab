import type { ToolContracts } from "./generated/tools";

export type SystemStatus = ToolContracts["system_status"]["output"];

export {
    oidcScopeDescriptions,
    oidcConsentSchema,
    oidcConsentDecisionSchema,
    oidcInteractionSchema,
} from "./oidcConsent";
export type { OidcConsent, OidcConsentDecision, OidcInteraction } from "./oidcConsent";

export { passwordPolicy } from "./passwordPolicy";
