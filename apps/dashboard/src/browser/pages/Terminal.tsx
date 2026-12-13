import { EmptyState, ErrorNotice, LoadingState, PageHeader } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ShieldAlert, SquareTerminal } from "lucide-react";
import { lazy, type ReactNode, Suspense, useLayoutEffect, useRef, useState } from "react";

import {
    type TerminalCatalog,
    terminalCatalogQuery,
} from "../features/terminal/terminalCatalogQuery";
import { closeTerminal } from "../features/terminal/terminalConnection";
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
 * @returns A tabbed terminal with a host menu. This sign-in's running shells come
 * back as tabs when the page opens, and later when a shell has no tab.
 */
export function Terminal() {
    const catalog = useQuery(terminalCatalogQuery);
    const [tabs, setTabs] = useState<readonly TerminalTab[]>([]);
    const [selected, setSelected] = useState<string>();
    // A tab connects once it is first selected, so restored tabs do not all take input.
    const [shown, setShown] = useState<ReadonlySet<string>>(() => new Set());
    // The catalog the tabs last took running shells from.
    const [synced, setSynced] = useState<TerminalCatalog>();
    // The tab selected when the page opened. Its shell may be in use in another view,
    // so it waits for the operator instead of taking the shell.
    const [restoredKey, setRestoredKey] = useState<string>();
    // Shells closed here, so a catalog read before they ended does not bring them back.
    const [dismissed, setDismissed] = useState<ReadonlySet<string>>(() => new Set());
    const [closing, setClosing] = useState<ReadonlySet<string>>(() => new Set());
    const [failure, setFailure] = useState<string>();
    // Close responses can arrive out of order. Never resume an already closed or closing neighbour.
    const available = useRef<readonly TerminalTab[]>([]);
    useLayoutEffect(() => {
        available.current = tabs.filter((item) => !closing.has(item.key));
    }, [tabs, closing]);
    const openButton = useRef<HTMLButtonElement>(null);
    const handles = useRef(new Map<string, TerminalHandle>());
    // The tab the operator opened or selected last. A close that finishes later keeps it.
    const choice = useRef<string>(undefined);
    // Tabs come from a catalog read after the page opened, not from the cache. Later
    // catalogs add running shells that have no tab, such as one whose first message
    // was lost.
    const fresh =
        catalog.isFetchedAfterMount && !catalog.isError ? catalog.data : undefined;
    if (fresh && fresh !== synced) {
        setSynced(fresh);
        const restoring = synced === undefined;
        const known = new Set(dismissed);
        for (const tab of tabs) {
            if (tab.session !== undefined) known.add(tab.session);
            if (tab.resume !== undefined) known.add(tab.resume);
        }
        const running = fresh.sessions
            // After the first catalog, only shells no view holds: a shell this page is
            // still opening is held already.
            .filter((shell) => !known.has(shell.id) && (restoring || !shell.attached))
            .map((shell) => ({
                key: shell.id,
                target: shell.target,
                label: shell.label,
                resume: shell.id,
            }));
        if (running.length > 0) setTabs([...tabs, ...running]);
        const first = running[0];
        if (restoring && first) {
            setSelected(first.key);
            setShown(new Set([first.key]));
            setRestoredKey(first.key);
        }
    }
    const targets = catalog.data?.targets ?? [];
    const active = tabs.find((tab) => tab.key === selected) ?? tabs.at(-1);
    const full = tabs.length >= MAX_SHELLS;
    const granted = catalog.data?.configured === true && catalog.data.granted;
    const show = (key: string) => setShown((current) => new Set(current).add(key));
    const open = (target: { readonly id: string; readonly label: string }) => {
        const key = crypto.randomUUID();
        choice.current = key;
        setTabs((current) => [
            ...current,
            { key, target: target.id, label: target.label },
        ]);
        setSelected(key);
        show(key);
    };
    // A tab of this page whose attempt began before the operator chose another one may
    // still take input when it completes. The chosen tab then takes it back.
    const reclaims = (key: string, view: string) =>
        choice.current === key &&
        [...handles.current].some(
            ([other, handle]) => other !== key && handle.view() === view
        );
    // Selecting a shell moves input to it, which asks for recent verification if needed.
    const select = (key: string) => {
        choice.current = key;
        setSelected(key);
        show(key);
        handles.current.get(key)?.activate();
        requestAnimationFrame(() => {
            if (choice.current === key) handles.current.get(key)?.focus();
        });
    };
    // Closing a tab ends its shell, also when the tab is not attached. A shell that is
    // still opening ends once the host has reported it. The tab stays until the
    // terminal host confirms, so no shell keeps running without a tab.
    const close = async (tab: TerminalTab) => {
        const current = active?.key === tab.key;
        const chosen = choice.current;
        setFailure(undefined);
        setClosing((keys) => new Set(keys).add(tab.key));
        const view = handles.current.get(tab.key);
        const closed = await (view?.close() ?? closeTerminal(tab.session ?? tab.resume));
        setClosing((keys) => new Set([...keys].filter((key) => key !== tab.key)));
        if (!closed.ended) {
            setFailure(`The shell on ${tab.label} could not be closed. Try again.`);
            return;
        }
        const { shell } = closed;
        if (shell !== undefined) setDismissed((shells) => new Set(shells).add(shell));
        setTabs((list) => list.filter((item) => item.key !== tab.key));
        // The neighbour follows only if the closed tab is still the operator's choice,
        // not when another tab was chosen while the shell was ending.
        if (choice.current === tab.key || (choice.current === chosen && current)) {
            const remaining = available.current.filter((item) => item.key !== tab.key);
            const right = tabs.slice(tabs.indexOf(tab) + 1);
            const next =
                remaining.find((item) => right.some((other) => other.key === item.key)) ??
                remaining.at(-1);
            if (next) select(next.key);
            else {
                choice.current = undefined;
                setSelected(undefined);
                requestAnimationFrame(() => {
                    if (!choice.current && document.activeElement === document.body)
                        openButton.current?.focus({ preventScroll: true });
                });
            }
        }
    };
    let content: ReactNode;
    // Until a catalog read on this page arrives, the tabs are not known. After that, a
    // failed refresh keeps the last host list, so open shells stay mounted.
    if (synced === undefined)
        content = catalog.isError ? (
            <ErrorNotice error={catalog.error} />
        ) : (
            <LoadingState label="Loading terminal hosts…" />
        );
    else if (granted || tabs.length > 0)
        content = (
            <>
                {/* The shells take the height left beside the header, page title and
                    footer, so the page does not scroll unless the window is very low. */}
                <section
                    aria-label="Shells"
                    className="flex h-[max(20rem,calc(100dvh-16.75rem))] flex-col"
                >
                    <TerminalTabs
                        tabs={tabs}
                        selected={active?.key}
                        targets={targets}
                        openButton={openButton}
                        full={full}
                        closing={closing}
                        onSelect={select}
                        onClose={(tab) => void close(tab)}
                        onOpen={open}
                    />
                    {failure && (
                        <p
                            role="alert"
                            className="shrink-0 border-x border-t border-primary-700 bg-surface-panel px-3 py-2 text-sm text-red-300"
                        >
                            {failure}
                        </p>
                    )}
                    {tabs.length === 0 ? (
                        <div className="flex min-h-0 flex-1 flex-col justify-center rounded-b-lg border border-primary-700 bg-surface-panel p-4 sm:p-6">
                            <div className="mx-auto w-full max-w-2xl">
                                <EmptyState
                                    icon={SquareTerminal}
                                    title="No shell is open"
                                    description="Use + to open a shell on a host. If your last security verification is not recent, you verify again first."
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
                                {(shown.has(tab.key) || tab.key === active?.key) && (
                                    <Suspense
                                        fallback={
                                            <LoadingState label="Loading terminal…" />
                                        }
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
                                            // Only a tab the operator opened or
                                            // selected takes its shell.
                                            take={
                                                shown.has(tab.key) &&
                                                tab.key !== restoredKey
                                            }
                                            label={tab.label}
                                            idleSeconds={
                                                catalog.data?.idleSeconds ?? undefined
                                            }
                                            onSwitched={(view) => reclaims(tab.key, view)}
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
                                )}
                            </div>
                        ))
                    )}
                </section>
            </>
        );
    else
        content = synced.configured ? (
            <EmptyState
                icon={ShieldAlert}
                title="Terminal access is not granted"
                description="Your account is not on the terminal host's list of operators."
            />
        ) : (
            <EmptyState
                icon={SquareTerminal}
                title="Terminal not configured"
                description="Configure a terminal host to open a shell."
            />
        );
    return (
        <div className="flex min-w-0 flex-col gap-4">
            <PageHeader
                icon={SquareTerminal}
                title="Terminal"
                description={
                    granted
                        ? "Reach containers and guests from their host's shell."
                        : undefined
                }
            />
            {content}
        </div>
    );
}
