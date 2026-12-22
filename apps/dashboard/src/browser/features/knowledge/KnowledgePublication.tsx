import { miraImprovementPolicy } from "@homelab/contracts/miraImprovement";
import { Button, buttonStyles, ConfirmDialog, Notice } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { ExternalLink, GitPullRequest, MessageSquare } from "lucide-react";
import { useState } from "react";

import { ChatDiffPreview } from "../mira/ChatDiffPreview";
import { useOperation } from "../operations/useOperation";
import { pageDiff } from "./document";
import { knowledge, type Page } from "./library";

const labels: Record<string, string> = {
    waiting: "Waiting for automation",
    reviewing: "Reviewing main",
    checking: "Checking on Main",
    queued: "Check queued",
    published: "Draft PR created",
    publishing: "Opening a draft PR",
    needs_attention: "Review the attempt in Jobs",
    failed: "Check failed",
    cancelled: "Check cancelled",
    stopped: "Review ended without a pull request",
};

/** Show the exact release edit and link the operator to its recorded attempt.
 * @param props - Current, changed release page in the owner's reader.
 * @returns Review, progress or the unmet publication requirement.
 */
export function KnowledgePublication({ page }: { readonly page: Page }) {
    const [confirm, setConfirm] = useState(false);
    const request = useOperation(
        ({ id, version, base }: { id: string; version: number; base: string }) =>
            knowledge.propose.mutate({ current: { id, version }, base })
    );
    const { publicationBase: base, publication: progress, incoming } = page;
    if (!incoming || page.reconcile || !page.origin?.startsWith("docs/")) return null;
    if (!base) {
        const max = miraImprovementPolicy.maximumFileBytes;
        return (
            <Notice tone="neutral">
                {new TextEncoder().encode(page.content).length > max
                    ? `Saved in Knowledge. A draft PR is limited to ${max / 1024} KiB per file.`
                    : "Saved in Knowledge. Verify the edit with a source and a recent check date to request a draft PR."}
            </Notice>
        );
    }
    const conversationId = progress?.conversation;
    const retry = !progress || progress.retry;
    return (
        <>
            <div className="flex min-w-0 flex-wrap items-center gap-2 rounded-xl border border-primary-700 bg-surface-card p-3 text-sm">
                <span className="min-w-0 flex-1 basis-36 text-primary-200">
                    {progress
                        ? (labels[progress.state] ?? "Review requested")
                        : "Changes since release"}
                </span>
                {conversationId && (
                    <Link
                        to="/mira/$conversationId"
                        params={{ conversationId }}
                        className={buttonStyles({ size: "sm", variant: "secondary" })}
                    >
                        <MessageSquare size={16} aria-hidden="true" /> Open chat
                    </Link>
                )}
                {progress?.number && (
                    <a
                        target="_blank"
                        rel="noreferrer"
                        href={
                            "https://github.com/rajohan/homelab/pull/" + progress.number
                        }
                        className={buttonStyles({ variant: "secondary", size: "sm" })}
                    >
                        <ExternalLink size={16} aria-hidden="true" /> PR #
                        {progress.number}
                    </a>
                )}
                {retry && (
                    <Button
                        icon={GitPullRequest}
                        size="sm"
                        variant="secondary"
                        onClick={() => setConfirm(true)}
                    >
                        Review for PR
                    </Button>
                )}
            </div>
            {confirm && retry && (
                <ConfirmDialog
                    title="Request a public draft PR?"
                    size="wide"
                    confirmLabel="Request draft PR"
                    variant="primary"
                    description="Review the Markdown for rajohan/homelab. Only this file will be submitted. Source metadata, related page selections and history stay in Knowledge. Merge and deployment are separate."
                    onClose={() => setConfirm(false)}
                    onConfirm={async () => {
                        await request.mutateAsync({
                            id: page.id,
                            version: page.version,
                            base,
                        });
                        setConfirm(false);
                    }}
                >
                    <ChatDiffPreview
                        text={pageDiff({ ...page, content: incoming }, page)}
                        truncated={false}
                    />
                </ConfirmDialog>
            )}
        </>
    );
}
