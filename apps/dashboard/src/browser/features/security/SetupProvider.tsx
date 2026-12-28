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
                Apply Edge&apos;s host files
            </Link>
        );
    if (step.action === "updates")
        return (
            <Link className="record-link font-medium" to="/updates" hash="software">
                Update it on the Updates page
            </Link>
        );
    if (step.action === "setup") return <span>The setup here does this.</span>;
    return <span>Nothing to do. Edge reports this by itself within a few minutes.</span>;
}
