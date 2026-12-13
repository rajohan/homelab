import type { MiraPublication } from "@homelab/contracts/miraPublication";
import {
    ActionGroup,
    Badge,
    Button,
    buttonStyles,
    Card,
    ErrorNotice,
    formatMetric,
    SectionHeader,
} from "@homelab/ui";
import { CircleX, ExternalLink, Globe, Upload } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AttachmentFileActions } from "./AttachmentFileActions";
import { ReviewModal } from "./ReviewModal";
import { miraStatusTone } from "./statusTone";

/**
 * Show the exact public destination and selected bytes before publication approval.
 * @returns Immutable review content and durable provider references using shared controls.
 */
export function PublicationReview({
    draft,
    refreshError,
    onClose,
}: {
    readonly draft: MiraPublication;
    readonly refreshError: Error | null;
    readonly onClose: () => void;
}) {
    const cancel = useOperation(() =>
        api.mira.publications.cancel.mutate({ id: draft.id, version: draft.version })
    );
    const approve = useOperation(() =>
        api.mira.publications.approve.mutate({
            id: draft.id,
            version: draft.version,
            contentHash: draft.contentHash,
            reviewedContent: draft.content,
        })
    );
    return (
        <ReviewModal
            refreshError={refreshError}
            title={draft.state === "draft" ? "Review publication" : "Publication details"}
            onClose={onClose}
            busy={approve.isPending || cancel.isPending}
        >
            <div className="space-y-4">
                <Card className="space-y-4">
                    <SectionHeader
                        title={draft.content.title}
                        icon={Globe}
                        badge={
                            <Badge tone={miraStatusTone(draft.state)}>
                                {draft.state.replaceAll("_", " ")}
                            </Badge>
                        }
                    />
                    <p className="text-sm wrap-anywhere text-primary-300">
                        {draft.content.target
                            ? `This replaces all existing files on ${draft.content.target.slug}.here.now. Changes made since the draft was prepared will stop publication.`
                            : "This creates a new here.now site."}{" "}
                        Anyone with the link can view every file below.
                    </p>
                    <div className="space-y-3 border-t border-primary-700 pt-4">
                        {draft.content.files.map((file) => (
                            <div
                                key={file.id}
                                className="flex flex-col gap-2 sm:flex-row sm:items-center"
                            >
                                <div className="min-w-0 flex-1 text-sm wrap-anywhere">
                                    <p>{file.path}</p>
                                    <p className="text-xs text-primary-400">
                                        {file.name} · {formatMetric(file.bytes, "bytes")}
                                        {" · "}
                                        {file.mediaType}
                                    </p>
                                </div>
                                <AttachmentFileActions file={file} />
                            </div>
                        ))}
                    </div>
                </Card>
                {draft.phase && <p className="text-sm text-primary-300">{draft.phase}</p>}
                {draft.message && (
                    <p className="text-sm text-primary-300">{draft.message}</p>
                )}
                {draft.state === "needs_attention" && draft.slug && (
                    <p className="text-xs wrap-anywhere text-primary-400">
                        Known site: {draft.slug} · Version:{" "}
                        {draft.providerVersionId ?? "Unknown"}
                    </p>
                )}
                {approve.error && <ErrorNotice error={approve.error} />}
                {cancel.error && <ErrorNotice error={cancel.error} />}
                <ActionGroup>
                    {(draft.state === "draft" || draft.state === "queued") && (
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
                    {draft.state === "published" && draft.slug && (
                        <a
                            href={`https://${draft.slug}.here.now/`}
                            target="_blank"
                            rel="noreferrer"
                            className={buttonStyles()}
                        >
                            <ExternalLink size={16} aria-hidden="true" />
                            Open site
                        </a>
                    )}
                    {draft.state === "needs_attention" && (
                        <a
                            href="https://here.now/"
                            target="_blank"
                            rel="noreferrer"
                            className={buttonStyles()}
                        >
                            <ExternalLink size={16} aria-hidden="true" />
                            Open here.now
                        </a>
                    )}
                    {draft.state === "draft" && (
                        <Button
                            icon={Upload}
                            busy={approve.isPending}
                            disabled={cancel.isPending}
                            onClick={() =>
                                void approve
                                    .mutateAsync(undefined)
                                    .then(onClose)
                                    .catch(() => {})
                            }
                        >
                            Publish publicly
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </ReviewModal>
    );
}
