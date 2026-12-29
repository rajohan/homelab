import type { SecurityChange } from "@homelab/contracts/security";
import { Notice, Timestamp } from "@homelab/ui";

const labels = {
    activate: "Blocking trial",
    confirm: "Keep blocking",
    observe: "Return to Observe",
    unblock: "Lift block",
    unexempt: "Remove exemption",
    setup: "Edge setup",
    connect: "CrowdSec connection",
    disconnect: "Disconnect CrowdSec",
    restore: "Restore exemptions",
} as const;

/** Report the last recorded result without implying that the mode is still in effect.
 * @param props - The change, its checks and any refusal.
 * @returns A timestamped result with evidence available on demand.
 */
export function LastChange({ change }: { readonly change: SecurityChange }) {
    const measured = change.measured;
    const checks = measured?.checks ?? [];
    const failed = checks.some((check) => !check.ok);
    const partial = measured?.complete === false || !!measured?.untried?.length;
    const result = measured ? "positive" : "neutral";
    return (
        <Notice tone={change.refused || failed || partial ? "warning" : result}>
            <p className="font-medium">
                {labels[change.action]}
                {measured?.client && " · " + measured.client}
            </p>
            <Timestamp className="text-xs" value={change.at} />
            {change.refused && <p>{change.refused}</p>}
            {measured?.complete === false && (
                <p>Setup incomplete. Check the remaining steps.</p>
            )}
            {!!measured?.untried?.length && (
                <p>Untested apps · {measured.untried.join(", ")}</p>
            )}
            {measured && measured.restored !== null && (
                <p>
                    {measured.restored} restored · {measured.skipped ?? 0} skipped ·{" "}
                    {measured.lifted?.length === 1
                        ? "1 block lifted"
                        : (measured.lifted?.length ?? 0) + " blocks lifted"}
                </p>
            )}
            {checks.length > 0 && (
                <details className="mt-2 text-xs" open={failed}>
                    <summary className="cursor-pointer font-medium">
                        Checks passed · {checks.filter((check) => check.ok).length}/
                        {checks.length}
                    </summary>
                    <ul className="mt-2 space-y-1">
                        {checks.map((check) => (
                            <li key={check.check}>
                                <strong className="font-semibold">
                                    {check.ok ? "Passed" : "Unconfirmed"} · {check.check}
                                </strong>{" "}
                                {check.detail}
                            </li>
                        ))}
                    </ul>
                </details>
            )}
        </Notice>
    );
}
