import { ChevronRight, LogOut, Monitor, MonitorX } from "lucide-react";

import {
    Badge,
    DropdownMenu,
    EmptyState,
    formatDateTime,
    IconButton,
    SectionPanel,
    SuccessNotice,
    Timestamp,
} from "../../../../index";
import type { AccountPanelProps } from "../../types";
import { sessionClient } from "./sessionClient";

/** Identify the current browser first and let the operator compare the full details before revoking.
 * @param props - Sessions in Auth order and the confirmation handler.
 * @returns Session disclosures with individual and account-wide sign-out controls.
 */
export function SessionsPanel({ data, onAction, notice }: AccountPanelProps) {
    const sessions = data.sessions.toSorted(
        (a, b) => Number(b.current) - Number(a.current)
    );
    return (
        <SectionPanel
            id="account-sessions"
            title="Active sessions"
            icon={Monitor}
            actions={
                sessions.length > 1 && (
                    <DropdownMenu
                        label="Session actions"
                        actions={[
                            {
                                id: "others",
                                label: "Log out others",
                                icon: MonitorX,
                                onSelect: () => onAction("others"),
                            },
                            {
                                id: "all",
                                label: "Log out all",
                                icon: LogOut,
                                danger: true,
                                onSelect: () => onAction("all"),
                            },
                        ]}
                    />
                )
            }
        >
            {sessions.length === 0 ? (
                <EmptyState message="No active sessions." />
            ) : (
                <ul aria-label="Active sessions" className="divide-y divide-primary-700">
                    {sessions.map((session) => {
                        const { icon: Icon, name } = sessionClient(session.userAgent);
                        return (
                            <li key={session.id} className="py-3 first:pt-0 last:pb-0">
                                <div className="relative min-w-0">
                                    <details className="group min-w-0">
                                        <summary className="me-13 flex min-h-11 min-w-0 cursor-pointer list-none items-center gap-2 rounded-lg py-1 text-sm transition-colors hover:text-accent-300 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none [&::-webkit-details-marker]:hidden">
                                            <Icon
                                                size={18}
                                                aria-hidden="true"
                                                className="mt-0.5 w-5 shrink-0 self-start text-primary-400"
                                            />
                                            <span className="min-w-0 flex-1 space-y-1 wrap-anywhere">
                                                <span className="flex flex-wrap items-center gap-x-2 gap-y-1 font-medium">
                                                    {name}
                                                    {session.current && (
                                                        <Badge tone="positive">
                                                            Current
                                                        </Badge>
                                                    )}
                                                </span>
                                                <span className="block text-xs text-primary-400">
                                                    Last active{" "}
                                                    <Timestamp
                                                        value={session.lastSeenAt}
                                                    />
                                                </span>
                                            </span>
                                            <ChevronRight
                                                aria-hidden="true"
                                                size={16}
                                                className="shrink-0 text-primary-400 group-open:rotate-90 motion-safe:transition-transform"
                                            />
                                        </summary>
                                        <div className="mt-2 space-y-1 rounded-lg bg-surface-card p-3 text-xs wrap-anywhere text-primary-300">
                                            <p>
                                                Started{" "}
                                                <Timestamp value={session.createdAt} />
                                            </p>
                                            <p>
                                                Expires by{" "}
                                                <Timestamp value={session.expiresAt} />
                                            </p>
                                            {session.userAgent && (
                                                <p className="pt-1 text-primary-400">
                                                    {session.userAgent}
                                                </p>
                                            )}
                                        </div>
                                    </details>
                                    <IconButton
                                        className="absolute inset-e-0 top-0"
                                        icon={session.current ? LogOut : MonitorX}
                                        label={
                                            session.current
                                                ? "Log out"
                                                : `Revoke session started ${formatDateTime(session.createdAt)}`
                                        }
                                        variant={session.current ? "ghost" : "danger"}
                                        onClick={() =>
                                            onAction({
                                                kind: "session",
                                                current: session.current,
                                                id: session.id,
                                            })
                                        }
                                    />
                                </div>
                            </li>
                        );
                    })}
                </ul>
            )}
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
        </SectionPanel>
    );
}
