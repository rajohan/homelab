import type { MiraMailDraft } from "@homelab/contracts/miraMail";
import {
    ActionGroup,
    BreakableName,
    Button,
    Card,
    ErrorNotice,
    SectionHeader,
} from "@homelab/ui";
import { CircleX, Mail, Paperclip, Send } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ActionStatus } from "./ActionStatus";
import { AttachmentFileActions } from "./AttachmentFileActions";
import { type ReviewControls, ReviewModal } from "./ReviewModal";

/**
 * Present the submitted content and provider footer disclosure before approval.
 * @returns An immutable review snapshot; stale versions cannot approve changed content.
 */
export function MailReview({
    draft,
    current,
    onClose,
}: Omit<ReviewControls, "current"> & {
    readonly current?: ReviewControls["current"];
    readonly draft: MiraMailDraft;
}) {
    const { reply, to, cc, bcc } = draft.content;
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
            current={current}
            title={
                draft.state === "draft" ? "Review email before sending" : "Email delivery"
            }
            onClose={onClose}
            busy={approve.isPending || cancel.isPending}
        >
            <div className="space-y-4">
                <Card className="@container/letter space-y-4">
                    <SectionHeader
                        title={draft.content.subject}
                        icon={Mail}
                        badge={<ActionStatus state={draft.state} />}
                    />
                    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1.5 text-sm wrap-anywhere [&>dd]:whitespace-pre-line [&>dt]:text-primary-400">
                        <dt>From</dt>
                        <dd>
                            <BreakableName>{draft.inboxId}</BreakableName>
                        </dd>
                        <dt>To</dt>
                        <dd>
                            <BreakableName>{to.join("\n")}</BreakableName>
                        </dd>
                        {cc.length > 0 && (
                            <>
                                <dt>Cc</dt>
                                <dd>
                                    <BreakableName>{cc.join("\n")}</BreakableName>
                                </dd>
                            </>
                        )}
                        {bcc.length > 0 && (
                            <>
                                <dt>Bcc</dt>
                                <dd>
                                    <BreakableName>{bcc.join("\n")}</BreakableName>
                                </dd>
                            </>
                        )}
                    </dl>
                    {reply && (
                        <dl className="grid gap-x-3 gap-y-1 border-t border-primary-700 pt-3 text-sm wrap-anywhere @min-[22rem]/letter:grid-cols-[auto_minmax(0,1fr)] @max-[22rem]/letter:[&>dd]:mb-1 [&>dt]:text-primary-400 @max-[22rem]/letter:[&>dt]:text-xs">
                            <dt>Thread</dt>
                            <dd>{reply.subject || "(no subject)"}</dd>
                            <dt>Original sender</dt>
                            <dd>
                                <BreakableName>{reply.from}</BreakableName>
                            </dd>
                            {!!reply.replyTo?.length && (
                                <>
                                    <dt>Original Reply-To</dt>
                                    <dd className="whitespace-pre-line">
                                        <BreakableName>
                                            {reply.replyTo.join("\n")}
                                        </BreakableName>
                                    </dd>
                                </>
                            )}
                        </dl>
                    )}
                    <div className="border-t border-primary-700 pt-4 text-sm wrap-anywhere whitespace-pre-wrap">
                        {draft.content.text}
                    </div>
                    {!!draft.content.attachments?.length && (
                        <div className="space-y-2 border-t border-primary-700 pt-4">
                            <SectionHeader title="Attachments" icon={Paperclip} />
                            <div className="divide-y divide-primary-700">
                                {draft.content.attachments.map((file) => (
                                    <AttachmentFileActions key={file.id} file={file} />
                                ))}
                            </div>
                        </div>
                    )}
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
