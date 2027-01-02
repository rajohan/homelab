import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { toolLabel } from "@homelab/contracts/miraChatCommand";
import { OpenArrow } from "@homelab/ui";

import { RelatedLink } from "../../layout/RelatedLink";

type Calls = NonNullable<ToolContracts["mira_runs_read"]["output"]["dashboard"]>;

/**
 * Show the account used for this receipt and any separately queued work.
 * @param props - Owner-visible calls, the enclosing tool and its outcome.
 * @returns A compact receipt with links to the recorded jobs.
 */
export function DashboardCallLinks({
    calls,
    tool,
    message,
}: {
    readonly calls: Calls;
    readonly tool: string;
    readonly message: string | null;
}) {
    const sources = new Set(
        calls.map(({ account, operation, state }) => {
            const label =
                tool === operation ? account : `${account} · ${toolLabel(operation)}`;
            return state === "completed" ? label : `${label} · ${state}`;
        })
    );
    const jobs = [...new Set(calls.flatMap((call) => call.jobs))];
    const links = jobs.map((id, index) => (
        <RelatedLink
            key={id}
            detail={{ kind: "job", id }}
            className="record-link inline-flex items-center py-1"
        >
            {jobs.length === 1 ? "View job" : `Job ${index + 1}`}
            <OpenArrow />
        </RelatedLink>
    ));
    return (
        <div className="grid min-w-0 gap-1">
            {message && <span>{message}</span>}
            <div className="flex flex-wrap items-center gap-x-2">
                <span className="min-w-0 wrap-anywhere">{[...sources].join(" · ")}</span>
                {jobs.length > 1 ? (
                    <details className="w-full">
                        <summary className="cursor-pointer py-1 text-primary-200">
                            {jobs.length} jobs
                        </summary>
                        <div className="flex max-h-40 flex-wrap gap-x-3 overflow-auto">
                            {links}
                        </div>
                    </details>
                ) : (
                    links
                )}
            </div>
        </div>
    );
}
