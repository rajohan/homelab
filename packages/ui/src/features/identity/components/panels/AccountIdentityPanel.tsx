import {
    AppWindow,
    KeyRound,
    LogOut,
    Monitor,
    ShieldAlert,
    ShieldCheck,
    Ticket,
    UserRound,
} from "lucide-react";

import { Button, Card, HeadingLabel, OpenArrow, Timestamp } from "../../../../index";
import type { AccountPanelProps } from "../../types";
import { ProfilePanel } from "./ProfilePanel";
import { sessionClient } from "./sessionClient";

/** Summarize the signed-in account, current session and recovery options from the same Auth snapshot.
 * @param props - Read-only account information and the existing verified action handler.
 * @returns Profile controls and shortcuts to the corresponding security sections.
 */
export function AccountIdentityPanel({ data, onAction, notice }: AccountPanelProps) {
    const session = data.sessions.find((s) => s.current);
    const current = session && sessionClient(session.userAgent);
    const methods = data.factors.length;
    const codes = data.recoveryCodesRemaining;
    const groups = [
        {
            href: "#sign-in",
            title: "Sign-in & recovery",
            icon: methods > 0 && codes > 0 ? ShieldCheck : ShieldAlert,
            rows: [
                {
                    icon: KeyRound,
                    count: methods,
                    label: methods === 1 ? "Security method" : "Security methods",
                    warning: methods === 0,
                },
                {
                    icon: Ticket,
                    count: codes,
                    label: codes === 1 ? "Unused recovery code" : "Unused recovery codes",
                    warning: codes === 0,
                },
            ],
        },
        {
            href: "#access",
            title: "Sessions & access",
            icon: Monitor,
            rows: [
                {
                    icon: Monitor,
                    count: data.sessions.length,
                    label:
                        data.sessions.length === 1 ? "Active session" : "Active sessions",
                },
                {
                    icon: AppWindow,
                    count: data.applications.length,
                    label:
                        data.applications.length === 1 ? "Approved app" : "Approved apps",
                },
            ],
        },
    ];
    return (
        <>
            <Card className="@container/profile relative overflow-hidden bg-[radial-gradient(ellipse_at_0%_0%,color-mix(in_srgb,var(--color-accent-400)_12%,transparent),transparent_65%)]">
                <div className="flex min-w-0 items-center gap-3">
                    <span className="grid size-11 shrink-0 place-items-center rounded-xl bg-accent-400/12 text-accent-300 ring-1 ring-accent-400/20 ring-inset">
                        <UserRound size={23} aria-hidden="true" />
                    </span>
                    <div className="min-w-0 flex-1">
                        <h2 className="text-xl font-semibold tracking-tight wrap-anywhere">
                            <span className="sr-only">Signed in as </span>
                            {data.user.username}
                        </h2>
                        {current && (
                            <p className="text-sm wrap-anywhere text-primary-300">
                                {current.name}
                            </p>
                        )}
                    </div>
                    <Button
                        size="sm"
                        variant="secondary"
                        icon={LogOut}
                        title="Log out"
                        aria-label="Log out"
                        disabled={!session}
                        className="@max-[16rem]/profile:size-11 @max-[16rem]/profile:px-0"
                        onClick={() => {
                            if (session)
                                onAction({
                                    kind: "session",
                                    current: true,
                                    id: session.id,
                                });
                        }}
                    >
                        <span className="@max-[16rem]/profile:hidden">Log out</span>
                    </Button>
                </div>
                {session && (
                    <p className="mt-2 text-xs text-primary-400 @min-[24rem]/profile:ps-14">
                        Signed in <Timestamp value={session.createdAt} />
                    </p>
                )}
                <ProfilePanel data={data} onAction={onAction} notice={notice} />
            </Card>
            <div className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))] gap-4">
                {groups.map((group) => (
                    <a
                        key={group.href}
                        href={group.href}
                        onClick={(event) => {
                            if (
                                event.detail ||
                                event.metaKey ||
                                event.ctrlKey ||
                                event.shiftKey ||
                                event.altKey
                            )
                                return;
                            // The shortcut is hidden on navigation. Hand keyboard focus to
                            // the active section link or its compact picker after the swap.
                            requestAnimationFrame(() => {
                                if (
                                    document.activeElement !== document.body ||
                                    globalThis.location.hash !== group.href
                                )
                                    return;
                                const controls = document.querySelectorAll<HTMLElement>(
                                    group.href + ' :is(button, [aria-current="location"])'
                                );
                                [...controls]
                                    .find(
                                        (control) => control.getClientRects().length > 0
                                    )
                                    ?.focus();
                            });
                        }}
                        className="group rounded-xl border border-primary-700 bg-surface-panel p-4 text-sm transition-colors hover:border-primary-600 hover:bg-primary-800/80 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none sm:p-5"
                    >
                        <div className="mb-3 flex items-start justify-between gap-2 border-b border-primary-700 pb-3">
                            <h2 className="text-base font-semibold tracking-tight group-hover:text-accent-300">
                                <HeadingLabel icon={group.icon}>
                                    {group.title}
                                </HeadingLabel>
                            </h2>
                            <OpenArrow className="mt-1 text-primary-400 group-hover:text-accent-300 motion-safe:group-hover:translate-x-0.5" />
                        </div>
                        {group.rows.map((row) => (
                            <span
                                key={row.label}
                                className="mt-2 flex items-center gap-3"
                            >
                                <row.icon
                                    aria-hidden="true"
                                    size={16}
                                    className="w-5 shrink-0 text-primary-400"
                                />
                                <span className="min-w-0 flex-1 text-primary-300">
                                    {row.label}
                                </span>
                                <span
                                    className={`text-base font-semibold tabular-nums ${"warning" in row && row.warning ? "text-amber-300" : "text-primary-50"}`}
                                >
                                    {row.count}
                                </span>
                            </span>
                        ))}
                    </a>
                ))}
            </div>
        </>
    );
}
