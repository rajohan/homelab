import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { MiraActionCursor, MiraAgent, MiraProposal } from "@homelab/contracts/mira";
import { formatDateTime, LoadingState, Modal, Timestamp } from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
    AlertCircle,
    ChevronsDown,
    ClipboardCheck,
    Clock3,
    MessageCircleQuestion,
    Reply,
    RotateCcw,
    ShieldCheck,
    X,
} from "lucide-react";
import { type ReactNode, Suspense, useState } from "react";

import { api } from "../../api/client";
import { type ActionRequest, ActionReview } from "./ActionReview";
import { MIRA, namedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionIcon } from "./AttentionIcon";
import type { CallCardState } from "./call/callReply";
import { ProposalReview } from "./ProposalReview";
import { QuestionReview } from "./QuestionReview";

const text = "text-sm text-primary-300";

/** What each kind of action request is called in the card. */
const actionKinds: Readonly<Record<ActionRequest["kind"], string>> = {
    code: "Code change",
    job: "Job",
    mail: "Email",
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

/** Present one request consistently in Chat and the compact call.
 * @param proposal - The pending request with its exact reviewed input.
 * @param review - Open its shared change review.
 * @param agents - Optional directory for the question sender's picture.
 * @param spoken - Partial responses for this specific voice request.
 * @returns The same question or approval entry for either surface.
 */
function proposalAttention(
    proposal: MiraProposal,
    review: () => void,
    agents: readonly MiraAgent[] | undefined,
    spoken?: CallCardState
): AttentionItem {
    if (proposal.tool === "mira_request_user_input") {
        const sender = namedAgent(proposal.agent ?? MIRA.name, agents);
        return {
            id: `proposal:${proposal.id}`,
            priority: ATTENTION_PRIORITY.question,
            expand: !!spoken,
            title: `${proposal.agent ?? MIRA.name} needs your input`,
            line: firstQuestion(proposal),
            picture: sender ? (
                <AgentPicture agent={sender} />
            ) : (
                <AttentionIcon icon={MessageCircleQuestion} tone="info" />
            ),
            body: (
                <QuestionReview
                    key={spoken?.answers.size ?? 0}
                    proposal={proposal}
                    spoken={spoken}
                />
            ),
            actions: [],
            open: { label: "Answer", icon: Reply },
        };
    }
    const unavailable = proposal.decision?.kind === "unavailable";
    const line = proposal.message ?? "Review the proposed change.";
    return {
        id: `proposal:${proposal.id}`,
        priority: ATTENTION_PRIORITY.approval,
        expand: !!spoken,
        title: unavailable
            ? "Request unavailable"
            : `${proposal.agent ?? MIRA.name} needs approval`,
        line,
        picture: <AttentionIcon icon={ShieldCheck} tone="warning" />,
        body: <p className={text}>{line}</p>,
        actions: [
            {
                label: unavailable ? "View request" : "Review",
                icon: ClipboardCheck,
                onClick: review,
            },
        ],
    };
}

/** Keep one set of cards and one review dialog across voice and text.
 * @param options - Chat's pending requests, optional active call and refresh callback.
 * @returns The cards for the attention slot and their shared change review.
 */
export function useProposalAttention({
    pending = [],
    agents,
    spoken,
    busy,
    refresh,
}: {
    readonly pending?: readonly MiraProposal[] | undefined;
    readonly agents?: readonly MiraAgent[] | undefined;
    readonly spoken?: CallCardState | undefined;
    readonly busy?: boolean;
    readonly refresh?: () => void;
}) {
    const [review, setReview] = useState<{
        readonly proposal: MiraProposal;
        readonly fromCall: boolean;
    }>();
    // The call already fetched this exact receipt. Use it until the chat poll
    // catches up. Keep other requests and their unfinished drafts in the queue.
    const list =
        spoken && !pending.some((entry) => entry.id === spoken.proposal.id)
            ? [spoken.proposal, ...pending]
            : pending;
    const voiceFor = (proposal: MiraProposal) =>
        spoken?.proposal.id === proposal.id &&
        spoken.proposal.inputHash === proposal.inputHash
            ? spoken
            : undefined;

    const items = list.map((proposal) => {
        const voice = voiceFor(proposal);
        return proposalAttention(
            proposal,
            () => setReview({ proposal, fromCall: !!voice }),
            agents,
            voice
        );
    });
    // Private arguments must be on screen for a spoken decision. Open the
    // ordinary Review once, and respect closing it even across surface changes.
    const auto =
        !busy && spoken?.openReview ? list.find((item) => voiceFor(item)) : undefined;
    const current = review?.proposal ?? auto;
    const voice = current && voiceFor(current);
    if (review && review.fromCall !== !!voice)
        setReview(voice ? { ...review, fromCall: true } : undefined);
    const closeReview = () => {
        voice?.dismissReview();
        setReview(undefined);
        refresh?.();
    };
    const dialog = current && (
        <Suspense
            key={current.id}
            fallback={
                <Modal title="Review proposed change" onClose={closeReview}>
                    <LoadingState label="Opening review…" />
                </Modal>
            }
        >
            <ProposalReview proposal={current} spoken={voice} onClose={closeReview} />
        </Suspense>
    );
    return { items, dialog };
}

/**
 * The durable requests that wait for the operator: questions, answered in the card, and
 * approvals and action requests, reviewed in their dialogs.
 * @param options - Optional chat, its agent directory, a linked request and the refresh interval for drafts.
 * @returns The attention items, open dialog, draft query and the resolved or dismissed link.
 */
export function useRequestAttention({
    conversationId,
    agents,
    request,
    spoken,
    actionInterval = 5000,
}: {
    readonly conversationId?: string;
    readonly agents?: readonly MiraAgent[] | undefined;
    readonly request?: string | undefined;
    readonly spoken?: CallCardState | undefined;
    readonly actionInterval?: number;
} = {}) {
    const [handled, setHandled] = useState<string>();
    const [review, setReview] = useState<ActionRequest>();
    const proposals = useQuery({
        queryKey: ["operations", "mira", "proposals", conversationId],
        queryFn: async ({ signal }) =>
            conversationId
                ? await api.mira.proposals.list.query({ id: conversationId }, { signal })
                : [],
        enabled: Boolean(conversationId),
        refetchInterval: 1500,
    });
    const actions = useInfiniteQuery({
        queryKey: ["operations", "mira", "action-requests", conversationId],
        queryFn: ({ pageParam, signal }) =>
            api.mira.proposals.actions.query(
                {
                    ...(conversationId ? { id: conversationId } : {}),
                    ...(pageParam ? { before: pageParam } : {}),
                },
                { signal }
            ),
        initialPageParam: undefined as MiraActionCursor | undefined,
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: actionInterval,
    });
    const cards = useProposalAttention({
        pending: proposals.data,
        agents,
        spoken,
        busy: !!review,
        refresh: () => void proposals.refetch(),
    });
    let items = cards.items;
    const drafts = new Map(
        (actions.data?.pages.flatMap((page) => page.rows) ?? []).map((action) => [
            `${action.kind}:${action.id}`,
            action,
        ])
    );
    for (const [key, action] of drafts) {
        const kind = actionKinds[action.kind];
        items.push({
            id: `action:${key}`,
            priority: ATTENTION_PRIORITY.approval,
            title: `${kind} approval`,
            line: formatDateTime(action.createdAt),
            picture: <AttentionIcon icon={ShieldCheck} tone="warning" />,
            body: (
                <p className={text}>
                    Requested <Timestamp value={action.createdAt} />
                </p>
            ),
            actions: [
                {
                    label: "Review",
                    icon: ClipboardCheck,
                    onClick: () => setReview(action),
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
                        if (conversationId) void proposals.refetch();
                        void actions.refetch();
                    },
                },
            ],
        });
    // A link identifies the request, never its contents. Resolve the link once
    // against current permissions before showing any question or review controls.
    if (handled && handled !== request) setHandled(undefined);
    if (request && request !== handled) {
        const draft = request.startsWith("action:");
        const source = draft ? actions : proposals;
        const loaded = source.isFetchedAfterMount && source.isSuccess;
        if (loaded && items.some((item) => item.id === request)) {
            setHandled(request);
        } else {
            const fallbackId = source.isError ? "requests:error" : "action:more";
            const fallback =
                source.isError || (loaded && draft)
                    ? items.find((item) => item.id === fallbackId)
                    : undefined;
            const loading = !loaded && !source.isError && !source.isPaused;
            const line = source.isPaused
                ? "Reconnect to check the selected request."
                : "The selected request is no longer pending in this chat.";
            // Reuse the retry or pagination action in place, without a second card.
            items = items.filter((item) => item.id !== request && item !== fallback);
            items.push({
                id: request,
                priority: fallback?.priority ?? ATTENTION_PRIORITY.approval,
                title:
                    fallback?.title ??
                    (loading ? "Loading request…" : "Request unavailable"),
                line: fallback?.line ?? (loading ? "" : line),
                picture: fallback?.picture ?? (
                    <AttentionIcon
                        icon={loading ? Clock3 : AlertCircle}
                        tone={loading ? "info" : "warning"}
                    />
                ),
                body: fallback?.body ?? (!loading && <p className={text}>{line}</p>),
                actions: loading
                    ? []
                    : [
                          {
                              label: "Dismiss",
                              icon: X,
                              variant: "secondary",
                              onClick: () => setHandled(request),
                          },
                          ...(fallback?.actions ?? []),
                      ],
            });
        }
    }
    let dialog: ReactNode = cards.dialog;
    if (review)
        dialog = (
            <ActionReview
                action={review}
                onClose={() => {
                    setReview(undefined);
                    void actions.refetch();
                }}
            />
        );
    return { items, dialog, actions, handled };
}
