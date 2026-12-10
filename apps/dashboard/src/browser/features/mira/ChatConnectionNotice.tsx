import { Button } from "@homelab/ui";
import { KeyRound, LogIn } from "lucide-react";

import type { ChatgptConnectionState } from "./useChatgptConnection";
import { useProviderConnections } from "./useProviderConnections";

/** Keep an interrupted sign-in reachable without exposing its code in the conversation.
 * @returns A compact notice only while a provider account needs attention.
 */
export function ChatConnectionNotice({
    auth,
    onSignIn,
}: {
    readonly auth: ChatgptConnectionState;
    readonly onSignIn: () => void;
}) {
    const { runtime, connections } = useProviderConnections(auth);
    // While Mira is offline every account says so, and one row is enough.
    const waiting = connections
        .filter(({ view }) => view.attention)
        .slice(0, runtime?.online === false ? 1 : undefined);
    if (waiting.length === 0) return null;
    return (
        <div className="mx-3 my-2 flex shrink-0 flex-col gap-2 rounded-lg border border-primary-700 bg-surface-card px-3 py-2">
            {waiting.map(({ account, view }) => {
                // Only the account signed in here offers its sign-in.
                const signIn =
                    account.provider === auth.data?.account.provider && auth.canOpen;
                return (
                    <div
                        key={account.provider}
                        className="flex flex-wrap items-center gap-x-3 gap-y-1"
                    >
                        <KeyRound
                            size={16}
                            aria-hidden="true"
                            className="shrink-0 text-amber-300"
                        />
                        <div className="min-w-36 flex-1 text-sm">
                            <p className="font-medium text-primary-100">
                                {account.name} · {view.label}
                            </p>
                            {!signIn && (
                                <p className="text-primary-300">{view.description}</p>
                            )}
                        </div>
                        {signIn && (
                            <Button
                                icon={LogIn}
                                size="sm"
                                variant="secondary"
                                onClick={onSignIn}
                            >
                                {auth.action}
                            </Button>
                        )}
                    </div>
                );
            })}
        </div>
    );
}
