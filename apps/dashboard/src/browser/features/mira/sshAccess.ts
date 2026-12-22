import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import { checkTerminalSshAccessOutput } from "@homelab/contracts/generated/httpValidators";

import { DashboardError } from "../../api/mcp";
import type { DesktopState } from "./desktopClient";

export type SshRequest = HttpContracts["terminalSshAccess"]["input"];
export type SshHost = HttpContracts["terminalSshAccess"]["output"]["hosts"][number];
export type ManagedKey = SshHost["keys"][number];
export type SshOffer = ManagedKey & { offer: string };
export type LocalReport = NonNullable<NonNullable<DesktopState["setupCheck"]>["report"]>;

/** Match both the pairing and its exact public key, including after replacing a PC.
 * @param a - Identity selected by the operator.
 * @param b - Identity reported by a host or the Windows app.
 * @returns Whether the same pairing and key are present.
 */
export function sameKey(a: ManagedKey, b: ManagedKey) {
    return a.computer === b.computer && a.fingerprint === b.fingerprint;
}

/** Render the same short host names used on the setup card and in confirmations.
 * @param alias - Alias from the reviewed SSH inventory.
 * @returns Display name of the host.
 */
export function sshHostName(alias: string) {
    if (alias === "ha") return "Home Assistant";
    if (["db", "nas", "pbs", "pve"].includes(alias)) return alias.toUpperCase();
    if (alias === "adguard") return "AdGuard";
    if (alias === "nextcloud") return "Nextcloud";
    return alias.charAt(0).toUpperCase() + alias.slice(1);
}

/** Ask the private terminal host to inspect or change the selected hosts once.
 * @param input - Operator selection with fingerprint, never a key or address.
 * @param signal - The current identity verification and modal lifetime.
 * @returns Individual results from the terminal host.
 */
export async function sshAccess(input: SshRequest, signal: AbortSignal) {
    const operation = httpOperations.terminalSshAccess;
    const response = await fetch(operation.path, {
        method: operation.method,
        credentials: "same-origin",
        cache: "no-store",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(input),
        signal,
    });
    const data: unknown = await response.json().catch(() => null);
    signal.throwIfAborted();
    if (!response.ok) {
        const message =
            data &&
            typeof data === "object" &&
            "message" in data &&
            typeof data.message === "string"
                ? data.message
                : "Could not confirm SSH access. Check the hosts again.";
        throw new DashboardError(message, response.status);
    }
    if (!checkTerminalSshAccessOutput(data))
        throw new Error("Invalid SSH access report. Check the hosts again.");
    if (input.action === "inspect" && !data.hosts.some((h) => h.status === "ready"))
        throw new Error("Could not check any hosts. SSH access is unknown.");
    return data.hosts;
}

/** Restrict subsequent local logins to the chosen hosts while preserving earlier access.
 * @param report - Current PC's inspection before the change.
 * @param key - The approved computer and exact public fingerprint.
 * @param results - Per-host status from the SSH service.
 * @returns The next local check, or nothing for another PC or an unconfirmed change.
 */
export function verification(
    report: LocalReport | null | undefined,
    key: ManagedKey,
    results: SshHost[]
) {
    if (
        !results.some((host) => host.status === "ready") ||
        !report?.computer ||
        !report.fingerprint ||
        !report.checkedHosts ||
        !sameKey(key, { computer: report.computer, fingerprint: report.fingerprint })
    )
        return;
    // A temporarily offline host must stay in scope, including when all 12
    // were approved. Only update the hosts confirmed by this operation.
    const hosts = new Set([...report.accessible, ...report.checkedHosts]);
    for (const host of results) {
        if (host.status !== "ready") continue;
        if (host.keys.some((k) => sameKey(k, key))) hosts.add(host.alias);
        else hosts.delete(host.alias);
    }
    return {
        action: "verifySsh" as const,
        computer: report.computer,
        fingerprint: report.fingerprint,
        hosts: [...hosts],
    };
}
