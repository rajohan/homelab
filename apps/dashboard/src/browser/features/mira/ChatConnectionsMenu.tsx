import { ActivityPanel, Badge, Button, Popover } from "@homelab/ui";
import { Bot, ChevronDown, KeyRound, LogIn, Radio } from "lucide-react";

import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useProviderConnections } from "./useProviderConnections";

/** Show Mira availability and every provider account in the chat header. Its dot takes
 * the worst state: red while Mira is offline or unknown, amber while an account needs the
 * operator or Mira is not ready, green otherwise.
 * @param auth - The operator's ChatGPT sign-in, which signs in from the chat's attention
 * slot.
 * @returns An anchored connection panel with the available sign-in action.
 */
export function ChatConnectionsMenu({ auth }: { readonly auth: ChatgptConnectionState }) {
    const { status, runtime, connections } = useProviderConnections(auth);
    let runtimeLabel = status.isError ? "Unavailable" : "Checking";
    if (runtime) {
        runtimeLabel = runtime.online ? "Waiting" : "Offline";
        if (runtime.ready) runtimeLabel = "Ready";
    }
    let dot = "bg-amber-400";
    if (status.isError || runtime?.online === false) dot = "bg-red-400";
    else if (runtime?.ready && !connections.some(({ view }) => view.attention))
        dot = "bg-emerald-400";
    // An account's own row already says what its state means for waiting work.
    const runtimeMessage =
        runtime?.message &&
        !connections.some(({ account }) => account.message === runtime.message)
            ? runtime.message
            : null;
    return (
        <Popover
            label={`Connection status: ${runtimeLabel}`}
            triggerStyle="label"
            layout="feed"
            panelClassName="w-[min(21rem,calc(100vw-1rem))]"
            trigger={
                <>
                    <span
                        aria-hidden="true"
                        className={`size-2 shrink-0 rounded-full ${dot}`}
                    />
                    <span className="chat-header-caption hidden @min-[28rem]/chat-header:inline">
                        {runtimeLabel}
                    </span>
                    <ChevronDown size={14} aria-hidden="true" />
                </>
            }
        >
            {({ close }) => (
                <ActivityPanel title="Connections" icon={Radio} onClose={close}>
                    <dl className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card px-3">
                        <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 py-3">
                            <dt className="flex items-center gap-2 text-sm font-medium">
                                <Bot
                                    size={17}
                                    aria-hidden="true"
                                    className="text-primary-300"
                                />{" "}
                                Mira
                            </dt>
                            <dd>
                                <Badge tone={runtime?.ready ? "positive" : "neutral"}>
                                    {runtimeLabel}
                                </Badge>
                            </dd>
                            {runtimeMessage && (
                                <dd className="col-span-2 mt-2 ps-6.25 text-sm text-primary-300">
                                    {runtimeMessage}
                                </dd>
                            )}
                        </div>
                        {connections.map(({ account, view }) => (
                            <div
                                key={account.provider}
                                className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 py-3"
                            >
                                <dt className="flex items-center gap-2 text-sm font-medium">
                                    <KeyRound
                                        size={17}
                                        aria-hidden="true"
                                        className="text-primary-300"
                                    />{" "}
                                    {account.name}
                                </dt>
                                <dd>
                                    <Badge tone={view.tone}>{view.label}</Badge>
                                </dd>
                                {view.attention && (
                                    <dd className="col-span-2 mt-2 ps-6.25 text-sm text-primary-300">
                                        {view.description}
                                    </dd>
                                )}
                            </div>
                        ))}
                    </dl>
                    {auth.canStart && (
                        <Button
                            icon={LogIn}
                            fullWidth
                            busy={auth.start.isPending}
                            busyLabel="Requesting a code…"
                            onClick={() => {
                                close();
                                auth.signIn();
                            }}
                        >
                            {auth.action}
                        </Button>
                    )}
                </ActivityPanel>
            )}
        </Popover>
    );
}
