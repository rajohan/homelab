import { FeedRow } from "@homelab/ui";
import { Cable } from "lucide-react";

import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { ConnectionPanel } from "./ConnectionPanel";

/** Keep diagnostics alongside devices and API accounts, with no service reads on entry.
 * @returns One navigation row and the selected connections inspector.
 */
export function IntegrationChecks() {
    const [opened, select] = useInspectorSelection<true>();
    return (
        <>
            <FeedRow
                icon={<Cable className="text-accent-300" />}
                detail={
                    <span className="text-xs leading-5 text-primary-400">
                        Mira, GitHub, mail and monitoring
                    </span>
                }
                render={({ className, children }) => (
                    <button
                        type="button"
                        aria-label="Open integration checks"
                        aria-expanded={!!opened}
                        className={className + " px-4 sm:px-5"}
                        onClick={() => select(opened ? undefined : true)}
                    >
                        {children}
                    </button>
                )}
            >
                <span className="font-semibold">Integration checks</span>
            </FeedRow>
            {opened && <ConnectionPanel onClose={() => select(undefined)} />}
        </>
    );
}
