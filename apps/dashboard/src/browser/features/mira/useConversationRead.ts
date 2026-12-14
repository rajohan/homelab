import type { MiraMessage } from "@homelab/contracts/mira";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";

import { api } from "../../api/client";
import { rememberChat } from "./lastChat";
import { countsAsUnread } from "./unreadCount";
import { useWindowAttention } from "./useWindowAttention";

/** How long the newest messages stay in view before they count as read. */
const SETTLE_MS = 800;

/**
 * The newest message the operator can have read.
 * @param messages - The newest messages, oldest first.
 * @returns The last message before the first reply that Mira or an agent is still writing
 * and that shows something. An empty one, which the transcript hides, is passed over: it
 * may be a placeholder whose reply came in parts of its own.
 */
function readable(messages: readonly MiraMessage[]): string | undefined {
    let through: string | undefined;
    for (const message of messages) {
        if (
            (message.role === "assistant" || message.sender) &&
            (message.state === "queued" || message.state === "streaming")
        ) {
            if (!message.content.trim() && message.attachmentIds.length === 0) continue;
            break;
        }
        through = message.id;
    }
    return through;
}

/**
 * Where the New divider goes.
 * @param messages - The newest messages, oldest first.
 * @param readThrough - The read marker.
 * @returns The first message after the marker that can be unread.
 */
function firstUnread(
    messages: readonly MiraMessage[],
    readThrough: string | null
): string | undefined {
    return messages.find(
        (message) => countsAsUnread(message) && (!readThrough || message.id > readThrough)
    )?.id;
}

/** What the operator has read, as this panel knows it. */
interface Reading {
    /** The read marker: the server's, or further where this panel marked it. */
    readonly marked: string | null;
    /** The server's marker this was last brought up to date with. */
    readonly server: string | null;
    /** Marked unread while open: nothing is marked read until a message after this one. */
    readonly held: string | undefined;
    /** Where the New divider goes, until the messages after it are read and the operator
     * scrolls or sends. */
    readonly newFrom: string | undefined;
    /** Whether the messages after the divider have been marked read. */
    readonly caughtUp: boolean;
}

/**
 * Mark an open conversation read while the operator can see its newest messages: the
 * page is visible, its window has focus and the transcript's end is in view. It is marked
 * once that lasts a moment, never while hidden, and without counting as the operator's
 * activity. A conversation marked unread while open stays so until a newer message.
 * @param options - The conversation as the panel has it.
 * @param options.id - The conversation.
 * @param options.ready - Whether it has been read from the server since the panel opened.
 * @param options.archived - Archived chats do not replace the last active selection.
 * @param options.readThrough - The server's read marker.
 * @param options.messages - Its newest messages, oldest first.
 * @returns Where the New divider goes; `onEndInView`, for the transcript to tell when its
 * end comes into view or leaves it; `onScrolled`, for it to tell that the operator
 * scrolled, which removes a divider whose messages are read; and `sent`, for the composer
 * to tell that a message went, which marks the conversation read and removes the divider.
 */
export function useConversationRead({
    id,
    ready,
    archived,
    readThrough,
    messages,
}: {
    readonly id: string;
    readonly ready: boolean;
    readonly archived: boolean;
    readonly readThrough: string | null | undefined;
    readonly messages: readonly MiraMessage[] | undefined;
}) {
    const client = useQueryClient();
    const attentive = useWindowAttention();
    const viewed = ready && attentive && !archived ? id : null;
    useEffect(() => rememberChat(client, viewed), [client, viewed]);
    const [endInView, setEndInView] = useState(false);
    const [reading, setReading] = useState<Reading | null>(null);
    const server = readThrough ?? null;
    const through = messages && readable(messages);

    // Follow the server's marker as it is read again: forward when another window or a
    // sent message moved it, back when the conversation was marked unread.
    if (ready && messages && reading === null)
        setReading({
            marked: server,
            server,
            held: undefined,
            newFrom: firstUnread(messages, server),
            caughtUp: false,
        });
    else if (reading && server !== reading.server) {
        const back =
            reading.marked !== null && (server === null || server < reading.marked);
        const marked =
            reading.marked !== null && server !== null && reading.marked > server
                ? reading.marked
                : server;
        // A marker that another window or the sidebar moved past the divider has read its
        // messages, so scrolling removes it as after this panel marked them.
        setReading(
            back && messages
                ? {
                      marked: server,
                      server,
                      held: through,
                      newFrom: firstUnread(messages, server),
                      caughtUp: false,
                  }
                : {
                      ...reading,
                      server,
                      marked,
                      caughtUp:
                          reading.caughtUp ||
                          (reading.newFrom !== undefined &&
                              marked !== null &&
                              marked >= reading.newFrom),
                  }
        );
    }

    const due =
        reading !== null &&
        attentive &&
        endInView &&
        through !== undefined &&
        (reading.marked === null || through > reading.marked) &&
        (reading.held === undefined || through > reading.held);
    useEffect(() => {
        if (!due || !through) return;
        const controller = new AbortController();
        const mark = async () => {
            try {
                await api.mira.conversations.seen.mutate(
                    { id, through },
                    { signal: controller.signal }
                );
            } catch {
                // A failed mark is tried again when the conversation is next in view.
                return;
            }
            setReading((current) =>
                current && (current.marked === null || through > current.marked)
                    ? {
                          ...current,
                          marked: through,
                          held: undefined,
                          caughtUp:
                              current.caughtUp ||
                              (current.newFrom !== undefined &&
                                  through >= current.newFrom),
                      }
                    : current
            );
            void client.invalidateQueries({
                queryKey: ["operations", "mira", "conversations"],
            });
        };
        const timer = setTimeout(() => void mark(), SETTLE_MS);
        return () => {
            clearTimeout(timer);
            controller.abort();
        };
    }, [client, id, due, through]);

    const dismiss = (always: boolean) =>
        setReading((current) =>
            current?.newFrom && (always || current.caughtUp)
                ? { ...current, newFrom: undefined }
                : current
        );
    return {
        newFrom: reading?.newFrom,
        onEndInView: setEndInView,
        onScrolled: () => dismiss(false),
        sent: () => dismiss(true),
    };
}
