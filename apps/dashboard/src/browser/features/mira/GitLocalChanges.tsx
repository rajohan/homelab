import type { GitTarget } from "@homelab/contracts/mira";
import { Notice, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Download } from "lucide-react";

import { api } from "../../api/client";
import { attachmentUrl } from "./attachmentUrl";
import { ChatDiffPreview } from "./ChatDiffPreview";
import { CodeFiles } from "./CodeFiles";

/** Load the exact plan or immutable check patch selected by the operator.
 * @param props - Owning scope and attachment identity.
 * @returns A shared diff or edit viewer independent of the current GitHub head.
 */
export function GitLocalChanges({
    id,
    target,
    snapshot,
}: {
    readonly id: string;
    readonly target: GitTarget;
    readonly snapshot: boolean;
}) {
    const query = useQuery({
        queryKey: ["operations", "mira", "git-source", target.kind, target.id, id],
        queryFn: ({ signal }) => api.mira.git.source.query({ target, id }, { signal }),
        gcTime: 0,
        retry: false,
    });
    const data = query.data;
    const label = snapshot ? "Workspace files" : "Check diff";
    return (
        <section aria-label={label} className="min-w-0 space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-1">
                <h4 className="text-sm font-medium text-primary-100">{label}</h4>
                <a
                    href={attachmentUrl(id)}
                    download={snapshot ? "edits.json" : "changes.txt"}
                    className="inline-flex min-h-9 items-center gap-1.5 rounded text-xs font-medium text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                >
                    <Download aria-hidden="true" size={14} />
                    Download
                </a>
            </div>
            <QueryStatus query={query} label="Reading recorded changes…" />
            {!query.error && data?.kind === "plan" && (
                <CodeFiles files={data.plan.files} />
            )}
            {!query.error &&
                data?.kind === "diff" &&
                (data.text.startsWith("diff --git ") ? (
                    <ChatDiffPreview text={data.text} truncated={false} />
                ) : (
                    <Notice tone="neutral" urgent={false}>
                        This run did not produce a file diff.
                    </Notice>
                ))}
        </section>
    );
}
