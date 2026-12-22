import { Notice } from "@homelab/ui";

import {
    type LocalReport,
    type ManagedKey,
    type SshHost,
    sshHostName,
} from "./sshAccess";

export type SshOutcome = {
    action: "grant" | "revoke" | "verify";
    results: SshHost[];
    local: "requested" | "unavailable" | "other";
};

function failure(status: SshHost["status"]) {
    if (status === "external") return "This key is managed outside Homelab.";
    if (status === "conflict") return "Check the trusted host key and the SSH files.";
    return "Access could not be confirmed. Check this host again.";
}

/** Distinguish a confirmed key change from an actual sign-in using the Windows agent.
 * @param props - Host results and the latest inspection from this PC.
 * @returns Host names grouped by their actual outcome, including partial failures.
 */
export function SshAccessResult({
    outcome,
    target,
    current,
    checking,
}: {
    outcome: SshOutcome;
    target: ManagedKey;
    current: LocalReport | null | undefined;
    checking: boolean;
}) {
    const { action, results, local } = outcome;
    const ready = results.filter((h) => h.status === "ready");
    const removed = action === "revoke";
    const matches =
        local === "requested" &&
        !checking &&
        current?.computer === target.computer &&
        current.fingerprint === target.fingerprint &&
        current.ssh === "configured";
    const verified = matches ? current.accessible : [];
    const confirmed = ready.filter((h) => removed || verified.includes(h.alias));
    const remaining = ready.filter((h) => !removed && !verified.includes(h.alias));
    const working = checking && local === "requested";
    return (
        <>
            {confirmed.length > 0 && (
                <Notice tone="positive">
                    {removed ? "Key removed" : "Sign-in verified"} ·{" "}
                    {confirmed.map((h) => sshHostName(h.alias)).join(", ")}
                </Notice>
            )}
            {remaining.length > 0 && (
                <Notice tone={working ? "neutral" : "warning"}>
                    {working
                        ? "Key installed. Checking sign-in"
                        : "Key installed, sign-in unverified"}{" "}
                    · {remaining.map((h) => sshHostName(h.alias)).join(", ")}
                </Notice>
            )}
            {results
                .filter((h) => h.status !== "ready")
                .map((host) => (
                    <Notice tone="warning" key={host.alias}>
                        {sshHostName(host.alias)} · {failure(host.status)}
                    </Notice>
                ))}
            {local === "unavailable" && (
                <Notice tone="warning">
                    Reopen SSH access on this PC to check its saved hosts.
                </Notice>
            )}
        </>
    );
}
