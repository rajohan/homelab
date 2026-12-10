import type { api } from "../../api/client";

/** One provider account's connection, in the shape every provider reports. */
export type ProviderConnection = Awaited<
    ReturnType<typeof api.mira.status.query>
>["providers"][number];

/** How the dashboard shows one provider account's connection. */
export type ConnectionView = {
    readonly label: string;
    readonly tone: "positive" | "warning" | "neutral" | "info";
    readonly description: string;
    /** Whether the operator should see the description without asking for it. */
    readonly attention: boolean;
};

/**
 * Describe a provider account's connection in the words every provider shares.
 * @param account - The account as the executor last reported it, while it is known.
 * @param online - Whether Mira's executor is running, while that is known.
 * @param failed - Whether the dashboard could not read the account.
 * @returns The badge label and tone, what the state means, and whether it needs the
 * operator.
 */
export function describeConnection(
    account: ProviderConnection | undefined,
    online: boolean | undefined,
    failed: boolean
): ConnectionView {
    if (failed || online === false || account?.state === "error") {
        let description = "The connection could not be checked. Retrying automatically.";
        if (online === false)
            description = account?.signIn
                ? "Mira is offline. Sign-in will be available when it reconnects."
                : "Mira is offline. The connection is checked again when it reconnects.";
        else if (account)
            description = `${account.name} status could not be verified. Retrying automatically.`;
        return { label: "Unavailable", tone: "warning", description, attention: true };
    }
    if (!account)
        return {
            label: "Checking",
            tone: "neutral",
            description: "Checking the connection…",
            attention: false,
        };
    if (account.state === "connected")
        return {
            label: "Connected",
            tone: "positive",
            description: `The shared ${account.name} sign-in is verified.`,
            attention: false,
        };
    return {
        label: account.state === "expired" ? "Sign-in expired" : "Signed out",
        tone: "warning",
        description: account.signIn
            ? `Sign in to resume messages waiting for ${account.name}.`
            : `Renew the deployment's ${account.name} sign-in to resume messages waiting for it.`,
        attention: true,
    };
}
