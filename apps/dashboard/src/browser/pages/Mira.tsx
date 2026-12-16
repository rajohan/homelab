import { Inspector, LoadingState } from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useParams, useSearch } from "@tanstack/react-router";
import { History, PanelLeftOpen } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import * as v from "valibot";

import { api } from "../api/client";
import { ChatConnectionsMenu } from "../features/mira/ChatConnectionsMenu";
import { ChatHistoryButton } from "../features/mira/ChatHistoryButton";
import { ChatPanel } from "../features/mira/ChatPanel";
import { ChatWelcome } from "../features/mira/ChatWelcome";
import { ConversationList } from "../features/mira/ConversationList";
import { lastChat } from "../features/mira/lastChat";
import { MemoryLibrary } from "../features/mira/MemoryLibrary";
import { useChatgptConnection } from "../features/mira/useChatgptConnection";

/** Keep chat, its history and the live browser within the dashboard workspace.
 * @returns Responsive chat navigation and the selected conversation.
 */
export function Mira() {
    const [choosingConversation, setChoosingConversation] = useState(false);
    const [launched, setLaunched] = useState<{ chat: string; grant: string }>();
    const [rail, setRail] = useState(true);
    const showHistory = useRef<HTMLButtonElement>(null);
    const hideHistory = useRef<HTMLButtonElement>(null);
    const previousRail = useRef(rail);
    useLayoutEffect(() => {
        if (previousRail.current !== rail) {
            previousRail.current = rail;
            (rail ? hideHistory : showHistory).current?.focus({ preventScroll: true });
        }
    }, [rail]);
    const [memory, setMemory] = useState(false);
    const auth = useChatgptConnection();
    const connectionControl = <ChatConnectionsMenu auth={auth} />;
    const parsed = v.safeParse(
        v.object({ conversationId: v.optional(v.pipe(v.string(), v.uuid())) }),
        useParams({ strict: false })
    );
    const search: unknown = useSearch({ strict: false });
    const decision = v.safeParse(v.object({ request: v.string() }), search);
    const settingsOpen = v.safeParse(
        v.object({ settings: v.literal(true) }),
        search
    ).success;
    const conversationId = parsed.success ? parsed.output.conversationId : undefined;
    const focus = v.safeParse(
        v.object({ message: v.pipe(v.string(), v.uuid()) }),
        search
    );
    const start = v.safeParse(
        v.object({
            channel: v.optional(v.pipe(v.string(), v.uuid())),
            agent: v.optional(v.pipe(v.string(), v.uuid())),
            context: v.optional(v.pipe(v.string(), v.uuid())),
        }),
        search
    );
    const channel = start.success ? start.output.channel : undefined;
    const agent = start.success && !channel ? start.output.agent : undefined;
    const fresh = v.safeParse(v.object({ new: v.literal(true) }), search).success;
    const client = useQueryClient();
    const handle = fresh && start.success && !channel ? start.output.context : undefined;
    const resume = !conversationId && !channel && !agent && !fresh;
    const destination = useQuery({
        queryKey: ["operations", "mira", "resume"],
        queryFn: ({ signal }) =>
            api.mira.conversations.resume.query({ id: lastChat(client) }, { signal }),
        enabled: resume,
        gcTime: 0,
        select: (result) => result.id,
    });
    const renderHistoryControl = (workspaceOpen = false) => (
        <>
            <ChatHistoryButton
                icon={History}
                label="Open chat history"
                className={workspaceOpen ? "" : "chat-split:hidden"}
                onClick={() => setChoosingConversation(true)}
            />
            {!rail && !workspaceOpen && (
                <ChatHistoryButton
                    ref={showHistory}
                    icon={PanelLeftOpen}
                    label="Show chat history"
                    className="chat-split:inline-flex hidden"
                    onClick={() => setRail(true)}
                />
            )}
        </>
    );
    // The chat pane: a conversation, the latest one while it is found, or a new chat.
    let chat: ReactNode;
    if (conversationId)
        chat = (
            <ChatPanel
                key={conversationId}
                id={conversationId}
                initialBrowser={
                    launched?.chat === conversationId ? launched.grant : undefined
                }
                onBrowserClose={() => setLaunched(undefined)}
                renderHistoryControl={renderHistoryControl}
                connectionControl={connectionControl}
                auth={auth}
                settingsOpen={settingsOpen}
                focusRequest={decision.success ? decision.output.request : undefined}
                focusMessage={focus.success ? focus.output.message : undefined}
                onMemory={() => setMemory(true)}
            />
        );
    else if (resume && (destination.isPending || destination.isFetching))
        chat = <LoadingState label="Opening chat…" />;
    else if (resume && destination.isSuccess && destination.data)
        chat = (
            <Navigate
                to="/mira/$conversationId"
                params={{ conversationId: destination.data }}
                replace
            />
        );
    else
        chat = (
            <ChatWelcome
                key={channel ?? handle ?? "direct"}
                contextHandle={handle}
                channel={channel}
                agent={agent}
                renderHistoryControl={renderHistoryControl}
                connectionControl={connectionControl}
                auth={auth}
                onMemory={() => setMemory(true)}
                onBrowser={setLaunched}
            />
        );
    return (
        <div className="@container/chat-workspace flex min-h-0 flex-1">
            <div className="group/workspace flex min-h-0 min-w-0 flex-1 overflow-clip bg-surface-panel sm:rounded-xl sm:border sm:border-primary-700">
                {rail && (
                    <aside className="chat-split:flex hidden w-[clamp(16rem,24%,20rem)] shrink-0 border-r border-primary-700 group-has-[[data-chat-side-pane]]/workspace:hidden">
                        <ConversationList
                            selected={conversationId}
                            onCollapse={() => setRail(false)}
                            collapseRef={hideHistory}
                        />
                    </aside>
                )}
                {chat}
            </div>
            {choosingConversation && (
                <Inspector
                    returnTo="chat"
                    title="Chat history"
                    onClose={() => setChoosingConversation(false)}
                >
                    <ConversationList
                        selected={conversationId}
                        embedded
                        onSelect={() => setChoosingConversation(false)}
                    />
                </Inspector>
            )}
            {memory && <MemoryLibrary onClose={() => setMemory(false)} />}
        </div>
    );
}
