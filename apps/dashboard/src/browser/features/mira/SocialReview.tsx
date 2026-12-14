import type { MiraSocialDraft } from "@homelab/contracts/miraSocial";
import {
    ActionGroup,
    Badge,
    Button,
    buttonStyles,
    Card,
    ErrorNotice,
    formatDateTime,
    FormField,
    Input,
    SectionHeader,
} from "@homelab/ui";
import { CircleX, ExternalLink, MessageSquare, Send } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { ReviewModal } from "./ReviewModal";
import { miraStatusTone } from "./statusTone";

/**
 * Display immutable text/target approval and a separate operator-only provider challenge.
 * @returns Shared scroll-bounded review controls; no raw challenge instruction is executed.
 */
export function SocialReview({
    draft,
    refreshError,
    onClose,
}: {
    readonly draft: MiraSocialDraft;
    readonly refreshError: Error | null;
    readonly onClose: () => void;
}) {
    const [answer, setAnswer] = useState("");
    const cancel = useOperation(() =>
        api.mira.social.cancel.mutate({ id: draft.id, version: draft.version })
    );
    const approve = useOperation(() =>
        api.mira.social.approve.mutate({
            id: draft.id,
            version: draft.version,
            contentHash: draft.contentHash,
            reviewedContent: draft.content,
        })
    );
    const verify = useOperation(() =>
        api.mira.social.verify.mutate({
            id: draft.id,
            version: draft.version,
            answer: answer.replace(",", "."),
        })
    );
    const busy = approve.isPending || verify.isPending || cancel.isPending;
    const title =
        draft.content.kind === "post" ? draft.content.title : "Comment or reply";
    const postId =
        draft.content.kind === "post" ? draft.providerId : draft.content.postId;
    return (
        <ReviewModal
            refreshError={refreshError}
            title={
                draft.state === "draft" ? "Review Moltbook draft" : "Moltbook submission"
            }
            onClose={onClose}
            busy={busy}
        >
            <div className="space-y-4">
                <Card className="space-y-4">
                    <SectionHeader
                        title={title}
                        icon={MessageSquare}
                        badge={
                            <Badge tone={miraStatusTone(draft.state)}>
                                {draft.state.replaceAll("_", " ")}
                            </Badge>
                        }
                    />
                    <p className="text-sm wrap-anywhere text-primary-300">
                        Posting as {draft.agentName} ·{" "}
                        {draft.content.kind === "post"
                            ? `Community: ${draft.content.community}`
                            : `Post: ${draft.content.postId}${draft.content.parentId ? ` · Parent comment: ${draft.content.parentId}` : ""}`}
                    </p>
                    <div className="border-t border-primary-700 pt-4 text-sm wrap-anywhere whitespace-pre-wrap">
                        {draft.content.text}
                    </div>
                </Card>
                {draft.state === "draft" && (
                    <p className="text-sm text-primary-300">
                        This sends the exact text above to Moltbook as public content.
                        Moltbook may require an additional verification before it becomes
                        visible.
                    </p>
                )}
                {draft.message && (
                    <p className="text-sm text-primary-300">{draft.message}</p>
                )}
                {draft.providerId && (
                    <p className="text-xs wrap-anywhere text-primary-400">
                        Content ID: {draft.providerId}
                    </p>
                )}
                {draft.state === "verification_required" && draft.challenge && (
                    <Card className="space-y-4">
                        <SectionHeader
                            title="Provider verification"
                            icon={MessageSquare}
                        />
                        <p className="text-sm wrap-anywhere whitespace-pre-wrap">
                            {draft.challenge}
                        </p>
                        {draft.expiresAt && (
                            <p className="text-xs text-primary-400">
                                Expires {formatDateTime(draft.expiresAt)}
                            </p>
                        )}
                        <FormField
                            label="Answer"
                            description="Use two decimal places, for example 15.00 or 15,00. You can submit once. An error will not create another post."
                        >
                            <Input
                                value={answer}
                                onChange={(event) => setAnswer(event.target.value)}
                                maxLength={16}
                                inputMode="decimal"
                                autoComplete="off"
                            />
                        </FormField>
                    </Card>
                )}
                {(approve.error || verify.error) && (
                    <ErrorNotice error={approve.error ?? verify.error} />
                )}
                {cancel.error && <ErrorNotice error={cancel.error} />}
                <ActionGroup>
                    {[
                        "draft",
                        "queued",
                        "verification_required",
                        "queued_verification",
                    ].includes(draft.state) && (
                        <Button
                            icon={CircleX}
                            variant="danger"
                            busy={cancel.isPending}
                            disabled={approve.isPending || verify.isPending}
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
                    {postId && (
                        <a
                            href={`https://www.moltbook.com/post/${encodeURIComponent(postId)}`}
                            target="_blank"
                            rel="noreferrer"
                            className={buttonStyles({
                                variant:
                                    draft.state === "submitted" ? "primary" : "secondary",
                            })}
                        >
                            <ExternalLink size={16} aria-hidden="true" />
                            Open post
                        </a>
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
                            Send publicly
                        </Button>
                    )}
                    {draft.state === "verification_required" && (
                        <Button
                            icon={Send}
                            busy={verify.isPending}
                            disabled={
                                cancel.isPending || !/^-?\d{1,12}[.,]\d{2}$/.test(answer)
                            }
                            onClick={() =>
                                void verify
                                    .mutateAsync(undefined)
                                    .then(onClose)
                                    .catch(() => {})
                            }
                        >
                            Submit answer
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </ReviewModal>
    );
}
