import type { MiraMailDraft } from "@homelab/contracts/miraMail";
import {
    ActionGroup,
    Badge,
    Button,
    Card,
    ErrorNotice,
    formatMetric,
    SectionHeader,
} from "@homelab/ui";
import { CircleX, Mail, Paperclip, Send } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AttachmentFileActions } from "./AttachmentFileActions";
import { ReviewModal } from "./ReviewModal";
import { miraStatusTone } from "./statusTone";

/**
 * Present the submitted content and provider footer disclosure before approval.
 * @returns An immutable review snapshot; stale versions cannot approve changed content.
 */
export function MailReview({
    draft,
    refreshError,
    onClose,
}: {
    readonly draft: MiraMailDraft;
    readonly refreshError: Error | null;
    readonly onClose: () => void;
}) {
    const cancel = useOperation(() =>
        api.mira.mail.cancel.mutate({ id: draft.id, version: draft.version })
    );
    const approve = useOperation(() =>
        api.mira.mail.approve.mutate({
            id: draft.id,
            version: draft.version,
            contentHash: draft.contentHash,
            reviewedReply: draft.content.reply ?? null,
            reviewedAttachments: draft.content.attachments ?? [],
        })
    );
    return (
        <ReviewModal
            refreshError={refreshError}
            title={
                draft.state === "draft" ? "Review email before sending" : "Email delivery"
            }
            onClose={onClose}
            busy={approve.isPending || cancel.isPending}
        >
            <div className="space-y-4">
                <Card className="space-y-4">
                    <SectionHeader
                        title={draft.content.subject}
                        icon={Mail}
                        badge={
                            <Badge tone={miraStatusTone(draft.state)}>
                                {draft.state.replaceAll("_", " ")}
                            </Badge>
                        }
                    />
                    <dl className="grid grid-cols-1 gap-x-4 gap-y-1 text-sm sm:grid-cols-[auto_minmax(0,1fr)] sm:gap-y-2 max-sm:[&>dd]:mb-1 [&>dt]:text-primary-400">
                        <dt className="whitespace-nowrap text-primary-400">From</dt>
                        <dd className="wrap-anywhere">{draft.inboxId}</dd>
                        <dt className="whitespace-nowrap text-primary-400">To</dt>
                        <dd className="wrap-anywhere">{draft.content.to.join(", ")}</dd>
                        <dt className="whitespace-nowrap text-primary-400">Cc</dt>
                        <dd className="wrap-anywhere">
                            {draft.content.cc.join(", ") || "None"}
                        </dd>
                        <dt className="whitespace-nowrap text-primary-400">Bcc</dt>
                        <dd className="wrap-anywhere">
                            {draft.content.bcc.join(", ") || "None"}
                        </dd>
                        {draft.content.reply && (
                            <>
                                <dt className="whitespace-nowrap text-primary-400">
                                    Thread
                                </dt>
                                <dd className="wrap-anywhere">
                                    {draft.content.reply.subject || "(no subject)"}
                                </dd>
                                <dt className="whitespace-nowrap text-primary-400">
                                    Original sender
                                </dt>
                                <dd className="wrap-anywhere">
                                    {draft.content.reply.from}
                                </dd>
                                {(draft.content.reply.replyTo?.length ?? 0) > 0 && (
                                    <>
                                        <dt className="whitespace-nowrap text-primary-400">
                                            Original Reply-To
                                        </dt>
                                        <dd className="wrap-anywhere">
                                            {draft.content.reply.replyTo!.join(", ")}
                                        </dd>
                                    </>
                                )}
                            </>
                        )}
                    </dl>
                    {(draft.content.attachments?.length ?? 0) > 0 && (
                        <div className="space-y-2 border-t border-primary-700 pt-4">
                            <SectionHeader title="Attachments" icon={Paperclip} />
                            {draft.content.attachments!.map((file) => (
                                <div
                                    key={file.id}
                                    className="flex flex-col gap-2 text-sm sm:flex-row sm:items-center"
                                >
                                    <span className="min-w-0 flex-1 wrap-anywhere">
                                        {file.name}{" "}
                                        <span className="text-primary-400">
                                            ({formatMetric(file.bytes, "bytes")} ·{" "}
                                            {file.mediaType})
                                        </span>
                                    </span>
                                    <AttachmentFileActions file={file} />
                                </div>
                            ))}
                        </div>
                    )}
                    <div className="border-t border-primary-700 pt-4 text-sm wrap-anywhere whitespace-pre-wrap">
                        {draft.content.text}
                    </div>
                </Card>
                <p className="text-sm text-primary-300">
                    AgentMail adds a “Sent via AgentMail” footer on its free plan. Paid
                    plans send without this footer.
                </p>
                {draft.message && (
                    <p className="text-sm text-primary-300">{draft.message}</p>
                )}
                {draft.providerMessageId && (
                    <p className="text-xs break-all text-primary-400">
                        Message ID: {draft.providerMessageId}
                    </p>
                )}
                {draft.providerThreadId && (
                    <p className="text-xs break-all text-primary-400">
                        Thread ID: {draft.providerThreadId}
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
                    {draft.state === "draft" && (
                        <Button
                            icon={Send}
                            busy={approve.isPending}
                            disabled={cancel.isPending}
                            onClick={() =>
                                void approve
                                    .mutateAsync(undefined)
                                    .then(onClose)
                                    .catch(() => {})
                            }
                        >
                            Confirm and send
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </ReviewModal>
    );
}
