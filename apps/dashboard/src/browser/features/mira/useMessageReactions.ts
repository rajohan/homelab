import type { MiraReaction } from "@homelab/contracts/mira";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/** A reaction of the operator's on its way to the server: given, or taken back. */
interface Pending {
    readonly messageId: string;
    readonly emoji: string;
    readonly given: boolean;
}

const mine = (reaction: MiraReaction | undefined) =>
    reaction?.reactors.some((who) => who.kind === "operator") ?? false;

/**
 * Show a conversation's reactions with the operator's own changes at once, before the
 * server has them, and as they were again when it refuses one.
 * @param conversationId - The conversation the reactions belong to.
 * @param reactions - The reactions the server last reported.
 * @returns Each message's reactions, a toggle for the operator's own, the latest
 * failure and a way to clear it.
 */
export function useMessageReactions(
    conversationId: string,
    reactions: readonly MiraReaction[]
) {
    const client = useQueryClient();
    const [pending, setPending] = useState<ReadonlyMap<string, Pending>>(new Map());
    // The last request for each message and emoji. A new one waits for it, so the server
    // gets the operator's changes in the order they were made.
    const queues = useRef(new Map<string, Promise<unknown>>());
    const operation = useOperation(
        (input: { messageId: string; emoji: string; remove: boolean }) =>
            api.mira.conversations.react.mutate({ id: conversationId, ...input })
    );
    const shown = new Map<string, MiraReaction[]>();
    for (const reaction of reactions)
        shown.set(reaction.messageId, [
            ...(shown.get(reaction.messageId) ?? []),
            reaction,
        ]);
    for (const { messageId, emoji, given } of pending.values()) {
        const current = shown.get(messageId) ?? [];
        const index = current.findIndex((reaction) => reaction.emoji === emoji);
        const reaction = current[index];
        if (mine(reaction) === given) continue;
        const reactors = given
            ? [...(reaction?.reactors ?? []), { kind: "operator" as const }]
            : (reaction?.reactors.filter((who) => who.kind !== "operator") ?? []);
        if (!reaction) shown.set(messageId, [...current, { messageId, emoji, reactors }]);
        else if (reactors.length === 0)
            shown.set(
                messageId,
                current.filter((_, at) => at !== index)
            );
        else shown.set(messageId, current.with(index, { ...reaction, reactors }));
    }
    function toggle(messageId: string, emoji: string) {
        const key = `${messageId} ${emoji}`;
        const change = {
            messageId,
            emoji,
            given: !mine(
                shown.get(messageId)?.find((reaction) => reaction.emoji === emoji)
            ),
        };
        setPending((current) => new Map(current).set(key, change));
        // The change shows until the transcript is read again after it, or is undone
        // when the server refuses it. A later change to the same emoji outlives it.
        const request = (queues.current.get(key) ?? Promise.resolve())
            .catch(() => {})
            .then(() =>
                operation.mutateAsync({ messageId, emoji, remove: !change.given })
            );
        queues.current.set(key, request);
        void request
            .then(() =>
                client.refetchQueries({
                    queryKey: ["operations", "mira", "conversation", conversationId],
                    exact: true,
                })
            )
            .catch(() => {})
            .finally(() => {
                if (queues.current.get(key) === request) queues.current.delete(key);
                setPending((current) => {
                    if (current.get(key) !== change) return current;
                    const next = new Map(current);
                    next.delete(key);
                    return next;
                });
            });
    }
    return { shown, toggle, error: operation.error, reset: operation.reset };
}
