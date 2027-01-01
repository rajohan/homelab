import { IconButton, LoadingState, QueryStatus } from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { ChevronDown, ChevronUp, Maximize2, Minus } from "lucide-react";
import { useContext, useState } from "react";

import { api } from "../../../api/client";
import { AgentPicture } from "../AgentPicture";
import { ChatPanel } from "../ChatPanel";
import { lastChat } from "../lastChat";
import { MemoryLibrary } from "../MemoryLibrary";
import { readChatUpdate } from "../readChatUpdate";
import { useChatgptConnection } from "../useChatgptConnection";
import { CallButton } from "./CallButton";
import { CallComputer } from "./CallComputer";
import { CallContext } from "./callContext";
import { CallPanel } from "./CallPanel";
import { CornerHistory } from "./CornerHistory";

/** Open the last viewed chat once. A notification or background run cannot change the target.
 * @returns Navigation and a compact rendering of the regular chat or the current call.
 */
export function CornerChat({ minimize }: { readonly minimize: () => void }) {
    const client = useQueryClient();
    const navigate = useNavigate();
    const { call } = useContext(CallContext);
    const [hint] = useState(() => lastChat(client));
    const [chosen, setChosen] = useState(call?.id);
    const [history, setHistory] = useState(false);
    const [memory, setMemory] = useState(false);
    const auth = useChatgptConnection();
    const resume = useQuery({
        queryKey: ["mira-quick-chat", hint],
        queryFn: ({ signal }) =>
            api.mira.conversations.resume.query({ id: hint }, { signal }),
        enabled: !chosen && !call,
        staleTime: "static",
        gcTime: 0,
    });
    const id = call?.id ?? chosen ?? resume.data?.id ?? null;
    // CallPanel replaces ChatPanel during a call. Follow the same run while work
    // is active. CallWork invalidates this key when it submits a new request.
    const queryKey = ["operations", "mira", "conversation", id];
    const chat = useQuery<Awaited<ReturnType<typeof readChatUpdate>>>({
        queryKey,
        enabled: !!call,
        ...(call && {
            queryFn: ({ signal }) =>
                readChatUpdate(call.id, client.getQueryData(queryKey), signal),
        }),
        refetchInterval: (query) => {
            const run = query.state.data?.run;
            return call && run && ["queued", "running"].includes(run.state)
                ? 5000
                : false;
        },
    }).data;
    const current = chat?.conversation;
    const title =
        current?.title ?? call?.title ?? (id ? "Opening chat…" : "Chat history");
    const choosing = !call && (history || (!id && resume.isSuccess));
    const available = id && current && !current.archivedAt && !current.assignment;
    let content;
    if (call) content = <CallPanel call={call} compact />;
    else if (choosing)
        content = (
            <CornerHistory
                selected={id}
                select={(next) => {
                    setChosen(next);
                    setHistory(false);
                }}
            />
        );
    else if (id)
        content = (
            <div className="group/workspace flex min-h-0 min-w-0 flex-1 overflow-clip">
                <ChatPanel
                    compact
                    id={id}
                    key={id}
                    auth={auth}
                    renderHistoryControl={() => null}
                    connectionControl={null}
                    settingsOpen={false}
                    initialBrowser={undefined}
                    onBrowserClose={() => {}}
                    onMemory={() => setMemory(true)}
                />
            </div>
        );
    else
        content = resume.isPending ? (
            <LoadingState label="Opening conversation…" />
        ) : (
            <QueryStatus query={resume} label="Opening chat…" />
        );
    return (
        <>
            <header className="flex shrink-0 items-center gap-0.5 border-b border-primary-700 bg-surface-heading py-1.5 ps-2 pe-1.5">
                <button
                    className="flex h-11 min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-lg px-2 text-left focus-visible:outline-2 focus-visible:outline-accent-300 hover:enabled:bg-white/6 disabled:cursor-default"
                    type="button"
                    aria-label={
                        choosing ? "Return to conversation" : "Switch conversation"
                    }
                    aria-expanded={choosing}
                    disabled={!!call || (!id && choosing)}
                    onClick={() => setHistory(!history)}
                >
                    <AgentPicture agent="mira" size="md" />
                    <span className="min-w-0 flex-1">
                        <span className="block text-sm font-semibold">Mira</span>
                        <span className="block truncate text-xs text-primary-300">
                            {choosing ? "Chat history" : title}
                        </span>
                    </span>
                    {!call &&
                        (choosing ? (
                            <ChevronUp
                                aria-hidden="true"
                                size={15}
                                className="shrink-0 text-primary-300"
                            />
                        ) : (
                            <ChevronDown
                                aria-hidden="true"
                                size={15}
                                className="shrink-0 text-primary-300"
                            />
                        ))}
                </button>
                {call ? (
                    <CallComputer key={call.id} run={chat?.run ?? null} />
                ) : (
                    <div className="size-11 shrink-0">
                        {id && available && !choosing && (
                            <CallButton chat={{ id, title }} />
                        )}
                    </div>
                )}
                <IconButton
                    icon={Maximize2}
                    label="Open full chat"
                    onClick={() => {
                        if (id)
                            void navigate({
                                to: "/mira/$conversationId",
                                params: { conversationId: id },
                                search: {},
                            });
                        else void navigate({ to: "/mira", search: {} });
                    }}
                />
                <IconButton icon={Minus} label="Minimize chat" onClick={minimize} />
            </header>
            {content}
            {memory && <MemoryLibrary onClose={() => setMemory(false)} />}
        </>
    );
}
