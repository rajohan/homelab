import type { SecurityChange } from "@homelab/contracts/security";
import { Notice, Timestamp } from "@homelab/ui";

const labels = {
    activate: "Blocking trial",
    confirm: "Blocking confirmation",
    observe: "Return to Observe",
    unblock: "Lifting a block",
    unexempt: "Removing an exemption",
} as const;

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
                {failed ? change.refused : "Edge confirmed the effect."}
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
