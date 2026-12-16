import type { MiraPublication } from "@homelab/contracts/miraPublication";
import {
    ActionGroup,
    Button,
    buttonStyles,
    Card,
    ErrorNotice,
    SectionHeader,
} from "@homelab/ui";
import { CircleX, ExternalLink, Globe, Upload } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ActionStatus } from "./ActionStatus";
import { AttachmentFileActions } from "./AttachmentFileActions";
import { type ReviewControls, ReviewModal } from "./ReviewModal";
import { useAttachmentViewer } from "./useAttachmentViewer";

/**
 * Show the exact public destination and selected bytes before publication approval.
 * @returns Immutable review content and durable provider references using shared controls.
 */
export function PublicationReview({
    draft,
    current,
    onClose,
}: ReviewControls & {
    readonly draft: MiraPublication;
}) {
    const viewer = useAttachmentViewer("review");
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
            inline
            current={current}
            title={draft.state === "draft" ? "Review publication" : "Publication details"}
            onClose={onClose}
            busy={approve.isPending || cancel.isPending}
        >
            <div className="space-y-4">
                <Card className="space-y-4">
                    <SectionHeader
                        title={draft.content.title}
                        icon={Globe}
                        badge={<ActionStatus state={draft.state} />}
                    />
                    <p className="text-sm wrap-anywhere text-primary-300">
                        {draft.content.target
                            ? `This replaces all existing files on ${draft.content.target.slug}.here.now. Publication stops if the site has changed since this review was prepared.`
                            : "This creates a new here.now site."}{" "}
                        Anyone with the link can view every file below.
                    </p>
                    <div className="divide-y divide-primary-700 border-t border-primary-700 pt-2">
                        {draft.content.files.map((file) => (
                            <AttachmentFileActions
                                key={file.path}
                                file={file}
                                path={file.path}
                                onPreview={() => viewer.open(file, draft.content.files)}
                            />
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
            {viewer.preview}
        </ReviewModal>
    );
}
