import { Button, Inspector, Modal, Notice, QueryStatus, RetryNotice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Eye } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";

export type ActionRequest = Awaited<
    ReturnType<typeof api.mira.proposals.actions.query>
>["rows"][number];

/**
 * Reuse the existing exact-content review for each Chat action and its durable outcome.
 * @returns A review dialog for the selected action.
 */
export function ActionReview({
    action,
    onClose,
}: {
    readonly action: Pick<ActionRequest, "kind" | "id">;
    readonly onClose: () => void;
}) {
    const { kind, id } = action;
    const Surface = kind === "job" || kind === "code" ? Inspector : Modal;
    const [check, setCheck] = useState<string>();
    // Fetch previews alongside the first request for details. A failed download can
    // be retried in the same surface without repeating a decision.
    const views = useQuery({
        queryKey: ["ui", "action-views"],
        queryFn: () =>
            import("./actionViews").catch((error: unknown) => {
                throw new Error("The review couldn't load. Check your connection.", {
                    cause: error,
                });
            }),
        staleTime: Infinity,
        retry: false,
    });
    const scope = kind === "job" ? "code_jobs" : kind;
    const current = useQuery({
        queryKey: ["operations", "mira", scope, "review", id],
        queryFn: ({ signal }) =>
            api.mira.proposals.action.query({ kind, id }, { signal }),
        refetchInterval: kind === "job" ? 3000 : 5000,
        gcTime: 0,
    });
    const details = current.data;
    // Follow delivery, but never replace a decision under the operator's pointer.
    const [opened, setOpened] = useState<{
        id: string;
        version: number;
        contentHash: string;
    }>();
    if (!details || !views.data)
        return (
            <Surface title="Action details" onClose={onClose}>
                <QueryStatus query={details ? views : current} label="Loading action…" />
            </Surface>
        );
    const { draft } = details;
    const { version, contentHash } = draft;
    if (opened?.id !== id) {
        setOpened({ id, version, contentHash });
    } else if (
        (draft.state === "draft" || draft.state === "verification_required") &&
        (opened.version !== version || opened.contentHash !== contentHash)
    ) {
        return (
            <Surface title="Request changed" onClose={onClose}>
                {current.error ? (
                    <RetryNotice query={current} />
                ) : (
                    <div className="space-y-4">
                        <Notice tone="warning">
                            Review the new version before continuing.
                        </Notice>
                        <Button
                            icon={Eye}
                            onClick={() => {
                                setCheck(undefined);
                                setOpened({ id, version, contentHash });
                            }}
                        >
                            Review latest version
                        </Button>
                    </div>
                )}
            </Surface>
        );
    }
    const review = { current, onClose };
    const { CodeJobDetails, CodeReview, MailReview, PublicationReview, SocialReview } =
        views.data;
    switch (details.kind) {
        case "code": {
            return (
                <CodeReview
                    draft={details.draft}
                    onCheck={() => setCheck(details.draft.content.checkId)}
                    {...review}
                >
                    {check && check === details.draft.content.checkId && (
                        <ActionReview
                            key={check}
                            action={{ kind: "job", id: check }}
                            onClose={() => setCheck(undefined)}
                        />
                    )}
                </CodeReview>
            );
        }
        case "job": {
            return <CodeJobDetails job={details.draft} {...review} />;
        }
        case "mail": {
            return <MailReview draft={details.draft} {...review} />;
        }
        case "publication": {
            return <PublicationReview draft={details.draft} {...review} />;
        }
        case "social": {
            return <SocialReview draft={details.draft} {...review} />;
        }
    }
}
