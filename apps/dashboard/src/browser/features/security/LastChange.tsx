import type { SecurityChange } from "@homelab/contracts/security";
import { Notice, Timestamp } from "@homelab/ui";

const labels = {
    activate: "Blocking trial",
    confirm: "Blocking confirmation",
    observe: "Return to Observe",
    unblock: "Lifting a block",
    unexempt: "Removing an exemption",
    setup: "Setup on Edge",
    connect: "Connecting to the Central API",
    disconnect: "Disconnecting from the Central API",
    restore: "Earlier exemptions",
} as const;

/** Put Edge's answer to a change that was not refused in one sentence.
 * @param change - The stored change with what Edge measured.
 * @returns What is true now, without claiming more than Edge reported.
 */
function result(change: SecurityChange) {
    const measured = change.measured;
    switch (change.action) {
        case "setup": {
            return measured?.complete
                ? "Detection runs. Edge is in Observe."
                : "The setup ran. The checklist shows what is still open.";
        }
        case "connect": {
            return "CrowdSec is signed in to its Central API.";
        }
        case "disconnect": {
            return "The registration and every listed address are gone from Edge.";
        }
        case "restore": {
            return (
                (measured?.restored ?? 0) +
                " exemptions taken over, " +
                (measured?.skipped ?? 0) +
                " left out, " +
                (measured?.lifted?.length ?? 0) +
                " blocks on their addresses lifted. No block and no mode was restored."
            );
        }
        case "confirm": {
            return measured?.untried?.length
                ? "Blocking is confirmed. Not asked for from outside during the trial: " +
                      measured.untried.join(", ") +
                      "."
                : "Blocking is confirmed. Every selected name was asked for from outside.";
        }
        default: {
            return "Edge confirmed the effect.";
        }
    }
}

/** Show what Edge answered to the last operator change, including each check behind a lifted block.
 * @param props - The stored change with Edge's refusal or measurements.
 * @returns A notice that reports success only where Edge confirmed the effect.
 */
export function LastChange({ change }: { readonly change: SecurityChange }) {
    const measured = change.measured;
    const failed = Boolean(change.refused);
    const checks = measured?.checks ?? [];
    const confirmed = checks.filter((check) => check.ok).length;
    const list = (
        <ul className="mt-1 space-y-1 text-xs">
            {checks.map((check) => (
                <li key={check.check}>
                    <strong className="font-semibold">
                        {check.ok ? "Confirmed" : "Not confirmed"} · {check.check}:
                    </strong>{" "}
                    {check.detail}
                </li>
            ))}
        </ul>
    );
    return (
        <Notice tone={failed ? "warning" : "positive"}>
            <p>
                <strong className="font-semibold">
                    Last change · {labels[change.action]}
                </strong>
                {measured?.client ? " for " + measured.client : ""} ·{" "}
                <Timestamp value={change.at} /> ·{" "}
                {failed ? change.refused : result(change)}
            </p>
            {checks.length > 0 && confirmed < checks.length && list}
            {checks.length > 0 && confirmed === checks.length && (
                <details className="mt-1 text-xs">
                    <summary className="cursor-pointer">
                        All {checks.length} checks confirmed
                    </summary>
                    {list}
                </details>
            )}
        </Notice>
    );
}
