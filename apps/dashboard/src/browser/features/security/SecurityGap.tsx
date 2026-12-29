import type { SecurityStatus } from "@homelab/contracts/security";
import { Notice, Timestamp } from "@homelab/ui";

/** Explain why requested blocking stopped and whether the operator needs to act.
 * @param props - The cause and outstanding checks reported by Edge.
 * @returns A warning that separates automatic recovery from a required new trial.
 */
export function SecurityGap({
    gap,
}: {
    readonly gap: NonNullable<SecurityStatus["divergence"]>;
}) {
    const waiting = gap.waiting.filter((item) => item !== gap.reason);
    return (
        <Notice tone="warning">
            <p>
                Blocking paused <Timestamp value={gap.since} />. {gap.reason}
            </p>
            <p>
                {gap.resumes
                    ? "Resumes when all checks pass."
                    : "Start a new trial to resume blocking."}
            </p>
            {waiting.length > 0 && (
                <details className="mt-2">
                    <summary className="cursor-pointer font-medium">
                        {waiting.length === 1
                            ? "1 pending check"
                            : waiting.length + " pending checks"}
                    </summary>
                    {waiting.map((item) => (
                        <p key={item} className="mt-1">
                            {item}
                        </p>
                    ))}
                </details>
            )}
        </Notice>
    );
}
