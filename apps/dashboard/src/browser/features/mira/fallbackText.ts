import type { MiraMessage } from "@homelab/contracts/mira";

type Fallback = NonNullable<MiraMessage["fallback"]>;
type Reason = Fallback["unavailable"][number]["reason"];

/** Why a model could not run work, as run details list it after the model's name. */
export const unavailableReasons: Record<Reason, string> = {
    disconnected: "account not connected",
    signedOut: "signed out",
    limited: "allowance spent or rate-limited",
    notOffered: "model not offered",
    failed: "provider failed to start",
    images: "cannot read the attached images",
};

/** The same, as what is said of the model in a sentence. */
const unavailableStates: Record<Reason, string> = {
    disconnected: "is not connected",
    signedOut: "is signed out",
    limited: "is rate-limited or out of allowance",
    notOffered: "is no longer offered",
    failed: "failed to start",
    images: "cannot read the attached images",
};

/**
 * Say which fallback model answered a reply and why the models before it could not.
 * @param fallback - The reply's fallback model and the models that could not run the turn.
 * @returns One line, such as "Answered with Haiku · GPT-6.2-Sol is rate-limited or out of allowance".
 */
export function fallbackLine(fallback: Fallback): string {
    return [
        `Answered with ${fallback.name}`,
        ...fallback.unavailable.map(
            (entry) => `${entry.name} ${unavailableStates[entry.reason]}`
        ),
    ].join(" · ");
}
