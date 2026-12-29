import type { SecurityStatus } from "@homelab/contracts/security";
import { Notice, Timestamp } from "@homelab/ui";

/** Say that blocking was confirmed and Edge is in Observe, why, and who closes the gap.
 * @param props - The gap as Edge reported it.
 * @returns A warning that names the cause and either what Edge waits for or what an operator has to do.
 */
export function SecurityGap({
    gap,
}: {
    readonly gap: NonNullable<SecurityStatus["divergence"]>;
}) {
    return (
        <Notice tone="warning">
            <p>
                <strong className="font-semibold">
                    Blocking is confirmed, but Edge is in Observe
                </strong>{" "}
                since <Timestamp value={gap.since} />: {gap.reason}
            </p>
            {gap.resumes ? (
                <p className="mt-1">
                    Edge turns blocking back on by itself with the confirmed terms once
                    every check passes. Blocks that ran out meanwhile do not come back.
                    Choose Stay in Observe to keep blocking off.
                </p>
            ) : (
                <p className="mt-1">
                    Blocking does not come back by itself. Start a new blocking trial and
                    confirm it to turn it on again.
                </p>
            )}
            {gap.waiting.length > 0 && (
                <>
                    <p className="mt-1">Still waiting for:</p>
                    <ul className="mt-1 list-disc space-y-1 ps-5">
                        {gap.waiting.map((item) => (
                            <li key={item}>{item}</li>
                        ))}
                    </ul>
                </>
            )}
        </Notice>
    );
}
