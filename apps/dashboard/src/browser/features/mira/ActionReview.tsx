import { Button, ErrorNotice, LoadingState, Modal, Notice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Eye } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { CodeJobDetails } from "./CodeJobDetails";
import { CodeReview } from "./CodeReview";
import { MailReview } from "./MailReview";
import { PublicationReview } from "./PublicationReview";
import { SocialReview } from "./SocialReview";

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
    if (!details)
        return (
            <Modal title="Action details" onClose={onClose}>
                {current.error ? (
                    <ErrorNotice error={current.error} />
                ) : (
                    <LoadingState label="Loading action…" />
                )}
            </Modal>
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
            <Modal title="Request changed" onClose={onClose}>
                <div className="space-y-4">
                    <Notice tone="warning">
                        Review the new version before continuing.
                    </Notice>
                    <Button
                        icon={Eye}
                        onClick={() => setOpened({ id, version, contentHash })}
                    >
                        Review latest version
                    </Button>
                </div>
            </Modal>
        );
    }
    const review = { refreshError: current.error, onClose };
    switch (details.kind) {
        case "code": {
            return (
                <CodeReview
                    draft={details.draft}
                    refreshing={current.isFetching}
                    {...review}
                />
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
