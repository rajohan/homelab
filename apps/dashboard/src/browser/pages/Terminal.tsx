import { Button, EmptyState, ErrorNotice, LoadingState, PageHeader } from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Server, ShieldAlert, SquareTerminal } from "lucide-react";
import { lazy, type ReactNode, Suspense, useRef, useState } from "react";

import { RunningShells } from "../features/terminal/RunningShells";
import { terminalCatalogQuery } from "../features/terminal/terminalCatalogQuery";
import { type TerminalTab, TerminalTabs } from "../features/terminal/TerminalTabs";
import type { TerminalHandle } from "../features/terminal/TerminalView";

// xterm.js loads only when a shell is shown.
const TerminalView = lazy(async () => {
    const { TerminalView } = await import("../features/terminal/TerminalView");
    return { default: TerminalView };
});

// The terminal host allows eight shells per operator.
const MAX_SHELLS = 8;

/**
 * Open operator shells on configured hosts, one tab per shell.
 * @returns This sign-in's running shells and a tabbed terminal with a host menu.
 */
export function Terminal() {
    const catalog = useQuery(terminalCatalogQuery);
    const client = useQueryClient();
    const [tabs, setTabs] = useState<readonly TerminalTab[]>([]);
    const [selected, setSelected] = useState<string>();
    const [ended, setEnded] = useState<ReadonlySet<string>>(() => new Set());
    const handles = useRef(new Map<string, TerminalHandle>());
    const targets = catalog.data?.targets ?? [];
    const active = tabs.find((tab) => tab.key === selected) ?? tabs.at(-1);
    const running = (catalog.data?.sessions ?? []).filter(
        (shell) =>
            !ended.has(shell.id) &&
            !tabs.some((tab) => tab.session === shell.id || tab.resume === shell.id)
    );
    const full = tabs.length >= MAX_SHELLS;
    const granted = catalog.data?.configured === true && catalog.data.granted;
    const add = (tab: TerminalTab) => {
        setTabs((current) => [...current, tab]);
        setSelected(tab.key);
    };
    const open = (target: { readonly id: string; readonly label: string }) =>
        add({ key: crypto.randomUUID(), target: target.id, label: target.label });
    // Selecting a shell moves input to it, which asks for recent verification if needed.
    const select = (key: string) => {
        setSelected(key);
        handles.current.get(key)?.activate();
        requestAnimationFrame(() => handles.current.get(key)?.focus());
    };
    const close = (tab: TerminalTab) => {
        const id = tab.session ?? tab.resume;
        if (handles.current.get(tab.key)?.close() && id)
            setEnded((current) => new Set(current).add(id));
        const index = tabs.findIndex((item) => item.key === tab.key);
        const rest = tabs.filter((item) => item.key !== tab.key);
        setTabs(rest);
        if (active?.key === tab.key) {
            const next = rest[Math.min(index, rest.length - 1)];
            if (next) select(next.key);
            else setSelected(undefined);
        }
        void client.invalidateQueries({ queryKey: terminalCatalogQuery.queryKey });
    };
    let content: ReactNode;
    // A failed refresh keeps the last host list, so open shells stay mounted.
    if (catalog.data === undefined && catalog.isError)
        content = <ErrorNotice error={catalog.error} />;
    else if (catalog.data === undefined)
        content = <LoadingState label="Loading terminal hosts…" />;
    else if (granted || tabs.length > 0)
        content = (
            <>
                {running.length > 0 && (
                    <RunningShells
                        shells={running}
                        disabled={full}
                        onResume={(shell) =>
                            add({
                                key: crypto.randomUUID(),
                                target: shell.target,
                                label: shell.label,
                                resume: shell.id,
                            })
                        }
                    />
                )}
                <section aria-label="Shells" className="flex min-h-80 flex-1 flex-col">
                    <TerminalTabs
                        tabs={tabs}
                        selected={active?.key}
                        targets={targets}
                        full={full}
                        onSelect={select}
                        onClose={close}
                        onOpen={open}
                    />
                    {tabs.length === 0 ? (
                        <div className="flex min-h-0 flex-1 flex-col justify-center rounded-b-lg border border-primary-700 bg-surface-panel p-4 sm:p-6">
                            <div className="mx-auto w-full max-w-2xl">
                                <EmptyState
                                    icon={SquareTerminal}
                                    title="No shell is open"
                                    description="Choose a host to open a shell on it, and use + for more. If your last security verification is older than five minutes, you verify again first."
                                    action={
                                        <ul
                                            aria-label="Hosts"
                                            className="flex flex-wrap gap-2"
                                        >
                                            {targets.map((target) => (
                                                <li key={target.id}>
                                                    <Button
                                                        variant="secondary"
                                                        size="sm"
                                                        disabled={full}
                                                        onClick={() => open(target)}
                                                    >
                                                        <Server
                                                            size={16}
                                                            aria-hidden="true"
                                                        />
                                                        {target.label}
                                                    </Button>
                                                </li>
                                            ))}
                                        </ul>
                                    }
                                />
                            </div>
                        </div>
                    ) : (
                        tabs.map((tab) => (
                            <div
                                key={tab.key}
                                id={`terminal-panel-${tab.key}`}
                                role="tabpanel"
                                aria-labelledby={`terminal-tab-${tab.key}`}
                                hidden={tab.key !== active?.key}
                                className="flex min-h-0 flex-1 flex-col"
                            >
                                <Suspense
                                    fallback={<LoadingState label="Loading terminal…" />}
                                >
                                    <TerminalView
                                        ref={(handle) => {
                                            if (!handle) return;
                                            handles.current.set(tab.key, handle);
                                            return () => {
                                                handles.current.delete(tab.key);
                                            };
                                        }}
                                        target={tab.target}
                                        session={tab.resume}
                                        label={tab.label}
                                        onReady={(ready) =>
                                            setTabs((current) =>
                                                current.map((item) =>
                                                    item.key === tab.key
                                                        ? {
                                                              ...item,
                                                              label: ready.label,
                                                              session: ready.session,
                                                          }
                                                        : item
                                                )
                                            )
                                        }
                                    />
                                </Suspense>
                            </div>
                        ))
                    )}
                </section>
            </>
        );
    else
        content = catalog.data.configured ? (
            <EmptyState
                icon={ShieldAlert}
                title="Terminal access is not granted"
                description="Your account is not on the terminal host's list of operators."
            />
        ) : (
            <EmptyState
                icon={SquareTerminal}
                title="The terminal is not configured"
                description="This dashboard has no terminal host to open shells with."
            />
        );
    return (
        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-4">
            <PageHeader
                icon={SquareTerminal}
                title="Terminal"
                description="Operator shells on configured hosts. Reach containers and guests from their host's shell."
            />
            {content}
        </div>
    );
}
