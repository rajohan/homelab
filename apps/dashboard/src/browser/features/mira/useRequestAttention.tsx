import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { MiraActionCursor, MiraProposal } from "@homelab/contracts/mira";
import { Modal } from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
    AlertCircle,
    ChevronsDown,
    ClipboardCheck,
    MessageCircleQuestion,
    Reply,
    RotateCcw,
    ShieldCheck,
} from "lucide-react";
import { type ReactNode, useState } from "react";

import { api } from "../../api/client";
import { type ActionRequest, ActionReview } from "./ActionReview";
import { MIRA } from "./agentAppearance";
import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import { ProposalReview } from "./ProposalReview";
import { QuestionReview } from "./QuestionReview";

const text = "text-sm text-primary-300";

/** What each kind of action request is called in the card. */
const actionKinds: Readonly<Record<ActionRequest["kind"], string>> = {
    code: "Code change",
    job: "Job",
    mail: "Email",
    publication: "Publication",
    social: "Social post",
};

/**
 * Read the first question a request for input asks, as its card's line.
 * @param proposal - The request for input.
 * @returns The question's title, or nothing when the request cannot be read.
 */
function firstQuestion(proposal: MiraProposal): string {
    const input = proposal.input;
    return checkProposalQuestionsInput(input)
        ? (input.questions[0]?.title.trim() ?? "")
        : "";
}

/**
 * The durable requests that wait for the operator: questions, answered in the card, and
 * approvals and action requests, reviewed in their dialogs.
 * @param conversationId - The conversation whose requests to show; none shows every
 * request, as a new chat does.
 * @returns The items for the attention slot, and the open review dialog.
 */
export function useRequestAttention(conversationId?: string): {
    readonly items: AttentionItem[];
    readonly dialog: ReactNode;
} {
    const [review, setReview] = useState<
        | { readonly kind: "proposal"; readonly proposal: MiraProposal }
        | { readonly kind: "action"; readonly action: ActionRequest }
    >();
    const proposals = useQuery({
        queryKey: ["operations", "mira", "proposals", conversationId],
        queryFn: async () =>
            conversationId
                ? await api.mira.proposals.list.query({ id: conversationId })
                : [],
        refetchInterval: 1500,
    });
    const actions = useInfiniteQuery({
        queryKey: ["operations", "mira", "action-requests", conversationId],
        queryFn: async ({ pageParam, signal }) => {
            let before = pageParam;
            // Covered drafts may fill a page; keep looking for a real human request.
            while (true) {
                const page = await api.mira.proposals.actions.query(
                    {
                        ...(conversationId ? { id: conversationId } : {}),
                        ...(before ? { before } : {}),
                    },
                    { signal }
                );
                if (page.rows.length > 0 || !page.nextCursor) return page;
                before = page.nextCursor;
            }
        },
        initialPageParam: undefined as MiraActionCursor | undefined,
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 5000,
    });
    const items: AttentionItem[] = (proposals.data ?? []).map((proposal) => {
        if (proposal.tool === "mira_request_user_input")
            return {
                id: `proposal:${proposal.id}`,
                priority: ATTENTION_PRIORITY.question,
                title: `${proposal.agent ?? MIRA.name} needs your input`,
                line: firstQuestion(proposal),
                picture: <AttentionIcon icon={MessageCircleQuestion} tone="info" />,
                body: <QuestionReview proposal={proposal} />,
                actions: [],
                open: { label: "Answer", icon: Reply },
            };
        const unavailable = proposal.decision?.kind === "unavailable";
        const line = proposal.message ?? "Review the proposed change.";
        return {
            id: `proposal:${proposal.id}`,
            priority: ATTENTION_PRIORITY.approval,
            title: unavailable ? "Request unavailable" : "Approval needed",
            line,
            picture: <AttentionIcon icon={ShieldCheck} tone="warning" />,
            body: <p className={text}>{line}</p>,
            actions: [
                {
                    label: unavailable ? "View request" : "Review",
                    icon: ClipboardCheck,
                    onClick: () => setReview({ kind: "proposal", proposal }),
                },
            ],
        };
    });
    const drafts = new Map(
        (actions.data?.pages.flatMap((page) => page.rows) ?? [])
            .filter((action) => action.state === "draft")
            .map((action) => [`${action.kind}:${action.id}`, action])
    );
    for (const [key, action] of drafts) {
        const kind = actionKinds[action.kind];
        items.push({
            id: `action:${key}`,
            priority: ATTENTION_PRIORITY.approval,
            title: "Approval needed",
            line: kind,
            picture: <AttentionIcon icon={ShieldCheck} tone="warning" />,
            body: <p className={text}>{kind} waiting for your approval.</p>,
            actions: [
                {
                    label: "Review",
                    icon: ClipboardCheck,
                    onClick: () => setReview({ kind: "action", action }),
                },
            ],
        });
    }
    if (actions.hasNextPage)
        items.push({
            id: "action:more",
            priority: ATTENTION_PRIORITY.approval + 1,
            title: "More requests",
            line: "Older requests may also wait for you.",
            picture: <AttentionIcon icon={ChevronsDown} tone="info" />,
            body: <p className={text}>Older requests may also wait for you.</p>,
            actions: [
                {
                    label: "Load more",
                    icon: ChevronsDown,
                    busy: actions.isFetchingNextPage,
                    busyLabel: "Loading requests…",
                    onClick: () => void actions.fetchNextPage(),
                },
            ],
        });
    const error = proposals.error ?? actions.error;
    if (error)
        items.push({
            id: "requests:error",
            priority: ATTENTION_PRIORITY.failed,
            title: "Requests could not be loaded",
            line: error.message,
            picture: <AttentionIcon icon={AlertCircle} tone="danger" />,
            body: <p className={text}>{error.message}</p>,
            actions: [
                {
                    label: "Try again",
                    icon: RotateCcw,
                    busy: proposals.isFetching || actions.isFetching,
                    busyLabel: "Loading requests…",
                    onClick: () => {
                        void proposals.refetch();
                        void actions.refetch();
                    },
                },
            ],
        });
    let dialog: ReactNode = null;
    if (review?.kind === "proposal")
        dialog = (
            <Modal title="Review proposed change" onClose={() => setReview(undefined)}>
                <ProposalReview
                    proposal={review.proposal}
                    onClose={() => {
                        setReview(undefined);
                        void proposals.refetch();
                    }}
                />
            </Modal>
        );
    else if (review?.kind === "action")
        dialog = (
            <ActionReview
                action={review.action}
                onClose={() => {
                    setReview(undefined);
                    void actions.refetch();
                }}
            />
        );
    return { items, dialog };
}
