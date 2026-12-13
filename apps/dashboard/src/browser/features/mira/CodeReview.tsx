import type { MiraCodePublication } from "@homelab/contracts/miraCode";
import {
    ActionGroup,
    Badge,
    Button,
    buttonStyles,
    Card,
    ErrorNotice,
    LoadingState,
    Modal,
    Notice,
    RefreshButton,
    SectionHeader,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import {
    CheckCheck as CheckCheckIcon,
    CircleX,
    Download,
    ExternalLink,
    GitPullRequest,
} from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { attachmentUrl } from "./attachmentUrl";
import { CodeFiles } from "./CodeFiles";
import { miraStatusTone } from "./statusTone";

/**
 * Review exact checked edits and PR text, then follow durable publication and read-only recovery.
 * @returns A bounded shared dialog; only a fresh verified source can be approved.
 */
export function CodeReview({
    draft: initial,
    onClose,
}: {
    readonly draft: MiraCodePublication;
    readonly onClose: () => void;
}) {
    const current = useQuery({
        queryKey: ["operations", "mira", "code", initial.id],
        queryFn: () => api.mira.code.read.query({ id: initial.id }),
        initialData: initial,
        refetchInterval: 5000,
    });
    const draft = current.data;
    const source = useQuery({
        queryKey: ["operations", "mira", "code-source", draft.id, draft.contentHash],
        queryFn: () => api.mira.code.source.query({ id: draft.id }),
        enabled: draft.state === "draft",
    });
    const verified = source.data?.contentHash === draft.contentHash;
    const cancel = useOperation(() =>
        api.mira.code.cancel.mutate({ id: draft.id, version: draft.version })
    );
    const approve = useOperation(() =>
        api.mira.code.approve.mutate({
            id: draft.id,
            version: draft.version,
            contentHash: draft.contentHash,
            reviewedContent: draft.content,
        })
    );
    const inspect = useOperation(() =>
        api.mira.code.inspect.mutate({ id: draft.id, version: draft.version })
    );
    const number = draft.number ?? draft.observation?.pullRequest?.number;
    return (
        <Modal
            title={draft.state === "draft" ? "Review code proposal" : "Code publication"}
            size="detail"
            onClose={onClose}
            dismissible={!approve.isPending && !cancel.isPending}
        >
            <div className="space-y-4">
                <Card className="space-y-4">
                    <SectionHeader
                        title={draft.content.title}
                        icon={GitPullRequest}
                        badge={
                            <Badge tone={miraStatusTone(draft.state)}>
                                {draft.state.replaceAll("_", " ")}
                            </Badge>
                        }
                    />
                    <p className="text-sm text-primary-300">
                        Pull request in rajohan/homelab · Mira · Base{" "}
                        {draft.content.commit.slice(0, 12)}
                    </p>
                    <p className="text-sm wrap-anywhere whitespace-pre-wrap text-primary-300">
                        {draft.content.body}
                    </p>
                </Card>
                {current.error && <ErrorNotice error={current.error} />}
                {draft.state === "draft" && (
                    <Card className="space-y-3">
                        <SectionHeader title="Checked files" icon={CheckCheckIcon} />
                        {source.isPending && <LoadingState label="Verifying edits…" />}
                        {source.error && <ErrorNotice error={source.error} />}
                        {source.data &&
                            (verified ? (
                                <CodeFiles files={source.data.plan.files} />
                            ) : (
                                <Notice tone="warning">
                                    The checked files belong to a different revision. Wait
                                    for the proposal to refresh before reviewing it.
                                </Notice>
                            ))}
                    </Card>
                )}
                {draft.message && (
                    <p className="text-sm text-primary-300">{draft.message}</p>
                )}
                {draft.branch && (
                    <p className="text-xs wrap-anywhere text-primary-400">
                        Branch: {draft.branch}
                    </p>
                )}
                {draft.phase && (
                    <p className="text-xs text-primary-400">
                        Last stage: {draft.phase.replaceAll("_", " ").replace(":", " · ")}
                    </p>
                )}
                {approve.error && <ErrorNotice error={approve.error} />}
                {inspect.error && <ErrorNotice error={inspect.error} />}
                {cancel.error && <ErrorNotice error={cancel.error} />}
                <ActionGroup>
                    {["draft", "queued"].includes(draft.state) && (
                        <Button
                            icon={CircleX}
                            variant="danger"
                            busy={cancel.isPending}
                            disabled={approve.isPending}
                            onClick={() =>
                                void cancel
                                    .mutateAsync(undefined)
                                    .then(onClose)
                                    .catch(() => {})
                            }
                        >
                            Cancel action
                        </Button>
                    )}
                    <a
                        className={buttonStyles({ variant: "secondary" })}
                        href={attachmentUrl(draft.content.edits.id)}
                        download="edits.json"
                    >
                        <Download size={16} />
                        Edit plan
                    </a>
                    {["published", "needs_attention"].includes(draft.state) && (
                        <RefreshButton
                            pendingLabel="Inspecting"
                            pending={inspect.isPending || draft.inspectionRequested}
                            onClick={() =>
                                void inspect.mutateAsync(undefined).catch(() => {})
                            }
                        >
                            Inspect GitHub
                        </RefreshButton>
                    )}
                    {number && (
                        <a
                            className={buttonStyles()}
                            href={`https://github.com/rajohan/homelab/pull/${number}`}
                            target="_blank"
                            rel="noreferrer"
                        >
                            <ExternalLink size={16} />
                            Open PR
                        </a>
                    )}
                    {draft.state === "draft" && (
                        <Button
                            busy={approve.isPending}
                            disabled={
                                cancel.isPending ||
                                current.isError ||
                                current.isFetching ||
                                source.isError ||
                                source.isFetching ||
                                !verified
                            }
                            onClick={() =>
                                void approve
                                    .mutateAsync(undefined)
                                    .then(onClose)
                                    .catch(() => {})
                            }
                        >
                            <GitPullRequest size={16} aria-hidden="true" />
                            Create pull request
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </Modal>
    );
}
