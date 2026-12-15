import { buttonStyles, Inspector, Notice, QueryStatus } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { MessageSquare } from "lucide-react";

import { CodeJobReport } from "./CodeJobReport";
import { useActionDetails } from "./useActionDetails";

/** Read one code run from Activity. Link back to its request for decisions.
 * @param props - Linked run, return to activity and exit to the request in chat.
 * @returns The read-only result or a retry when the record cannot be loaded.
 */
export function CodeJobReceipt({
    id,
    onClose,
    onRequest,
}: {
    readonly id: string;
    readonly onClose: () => void;
    readonly onRequest: () => void;
}) {
    const current = useActionDetails({ kind: "job", id });
    const job = current.data?.kind === "job" ? current.data.draft : undefined;
    return (
        <Inspector title="Code execution details" onClose={onClose}>
            <QueryStatus query={current} label="Loading code run…" />
            {current.isSuccess &&
                (job?.id === id ? (
                    <div className="space-y-4">
                        {job.state === "draft" &&
                            job.cleanup !== "pending" &&
                            job.conversationId && (
                                <Link
                                    to="/mira/$conversationId"
                                    params={{ conversationId: job.conversationId }}
                                    search={{ request: "action:job:" + id }}
                                    className={buttonStyles({
                                        variant: "secondary",
                                        size: "sm",
                                    })}
                                    onClick={onRequest}
                                >
                                    <MessageSquare size={16} aria-hidden="true" />
                                    Show request in chat
                                </Link>
                            )}
                        <CodeJobReport job={job} />
                    </div>
                ) : (
                    <Notice tone="warning">This code run is unavailable.</Notice>
                ))}
        </Inspector>
    );
}
