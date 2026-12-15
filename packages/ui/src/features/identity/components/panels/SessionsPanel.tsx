import { LogOut, Monitor } from "lucide-react";

import { Timestamp } from "../../../../components/Inventory/Timestamp";
import { ActionGroup, Badge, Button, SuccessNotice } from "../../../../index";
import { formatDateTime } from "../../../../lib/formatDateTime";
import type { AccountPanelProps } from "../../types";
import { SettingsSection } from "./SettingsSection";
/**
 * List active sessions and offer explicit individual or grouped revocation actions.
 * @returns The component's rendered content for its current state.
 */
export function SessionsPanel({ data, onAction, notice }: AccountPanelProps) {
    return (
        <SettingsSection
            id="account-sessions"
            title="Active sessions"
            icon={Monitor}
            actions={
                <ActionGroup>
                    <Button
                        icon={LogOut}
                        size="sm"
                        variant="danger"
                        onClick={() => onAction("all")}
                    >
                        Log out all
                    </Button>
                    <Button
                        icon={LogOut}
                        size="sm"
                        variant="secondary"
                        disabled={!data.sessions.some((session) => !session.current)}
                        onClick={() => onAction("others")}
                    >
                        Log out others
                    </Button>
                </ActionGroup>
            }
        >
            <ul className="space-y-2">
                {data.sessions.map((session) => (
                    <li
                        key={session.id}
                        className="flex flex-col gap-3 rounded-lg border border-primary-700 bg-surface-card p-3 min-[30rem]:flex-row min-[30rem]:items-center min-[30rem]:justify-between"
                    >
                        <div className="min-w-0 flex-1">
                            <p className="flex flex-wrap items-center gap-2 text-sm font-medium">
                                Browser session{" "}
                                {session.current && (
                                    <Badge tone="positive">Current</Badge>
                                )}
                            </p>
                            <p className="mt-1 text-xs wrap-anywhere text-primary-300">
                                {session.userAgent}
                            </p>
                            <p className="mt-1 text-xs text-primary-400">
                                Started <Timestamp value={session.createdAt} />
                            </p>
                            <p className="text-xs text-primary-400">
                                Last active <Timestamp value={session.lastSeenAt} />
                            </p>
                        </div>
                        <Button
                            icon={LogOut}
                            size="sm"
                            aria-label={
                                session.current
                                    ? "Log out"
                                    : `Revoke session started ${formatDateTime(session.createdAt)}`
                            }
                            variant={session.current ? "danger" : "secondary"}
                            onClick={() =>
                                onAction({
                                    kind: "session",
                                    current: session.current,
                                    id: session.id,
                                })
                            }
                        >
                            {session.current ? "Log out" : "Revoke"}
                        </Button>
                    </li>
                ))}
            </ul>
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
        </SettingsSection>
    );
}
