import type { SecurityStatus } from "@homelab/contracts/security";
import { Link } from "@tanstack/react-router";

/** Say who provides a setup step that is still open.
 * @param props - The open step as Edge reported it.
 * @returns The place where an operator acts, or that nobody has to.
 */
export function SetupProvider({
    step,
}: {
    readonly step: SecurityStatus["setup"]["steps"][number];
}) {
    if (step.action === "host-files")
        return (
            <Link className="record-link font-medium" to="/updates" hash="configuration">
                Open configuration
            </Link>
        );
    if (step.action === "updates")
        return (
            <Link className="record-link font-medium" to="/updates" hash="software">
                Open updates
            </Link>
        );
    return null;
}
