import type { GitTarget } from "@homelab/contracts/mira";
import {
    Button,
    DetailSection,
    EmptyState,
    listContinuation,
    QueryStatus,
    ScrollList,
} from "@homelab/ui";
import { GitPullRequest, Link2 } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";

import { GitLinkForm } from "./GitLinkForm";
import { GitRevision } from "./GitRevision";
import { useExpandedRow } from "./useExpandedRow";
import { useGitHistory } from "./useGitHistory";

/** Show work in its original context, including PRs and checks from delegated assignments.
 * @param props - Scope, run activity and whether local links can be changed.
 * @returns The same paged change feed in the chat workspace or a task section.
 */
export function GitPanel({
    target,
    active,
    readOnly,
    work,
}: {
    readonly target: GitTarget;
    readonly active: boolean;
    readonly readOnly: boolean;
    /** Keep the initial link action in the work header until the task has Git activity. */
    readonly work?: (link: ReactNode) => ReactNode;
}) {
    const query = useGitHistory(target, active);
    const [linking, setLinking] = useState(false);
    const [selected, toggle] = useExpandedRow<string>();
    const area = useRef<HTMLDivElement>(null);
    const trigger = useRef<HTMLButtonElement>(null);
    // A history page without PRs skips the GitHub availability check.
    const rows =
        query.error && !query.isFetchNextPageError
            ? []
            : (query.data?.pages.flatMap(({ rows, canInspect }) =>
                  rows.map((entry) => ({ entry, canInspect }))
              ) ?? []);
    const task = target.kind === "task";
    useLayoutEffect(() => {
        if (linking) area.current?.querySelector("input")?.focus();
    }, [linking]);
    function close() {
        setLinking(false);
        requestAnimationFrame(() => trigger.current?.focus({ preventScroll: true }));
    }
    const add = !readOnly && !linking && (
        <Button
            icon={Link2}
            variant="secondary"
            size="sm"
            title="Link PR"
            className="@max-[16rem]/task-actions:gap-1.5 @max-[16rem]/task-actions:px-2 @max-[13rem]/task-actions:not-only:w-11 @max-[13rem]/task-actions:not-only:[&>span]:sr-only"
            ref={trigger}
            onClick={() => setLinking(true)}
        >
            <span>Link PR</span>
        </Button>
    );
    const feed = (
        <div ref={area} className="grid min-w-0 grid-cols-1 gap-3">
            {linking && (
                <GitLinkForm target={target} readOnly={readOnly} onClose={close} />
            )}
            {rows.length === 0 && (
                <QueryStatus query={query} label="Loading Git activity…" />
            )}
            {query.isSuccess && rows.length === 0 && !linking && (
                <EmptyState message="No linked pull requests or code changes." />
            )}
            {rows.length > 0 && (
                <ScrollList
                    label="Git activity"
                    rows={rows}
                    getKey={({ entry }) => entry.kind + entry.id}
                    renderItem={({ entry, canInspect }) => (
                        <GitRevision
                            target={target}
                            entry={entry}
                            readOnly={readOnly}
                            canInspect={canInspect}
                            expanded={selected === entry.kind + entry.id}
                            onToggle={(button) => toggle(entry.kind + entry.id, button)}
                        />
                    )}
                    continuation={listContinuation(query, "Loading earlier changes…")}
                />
            )}
        </div>
    );
    if (task) {
        const empty = query.isSuccess && rows.length === 0 && !linking;
        return (
            <>
                {work?.(empty ? add : null)}
                {!empty && (
                    <DetailSection title="Git" icon={GitPullRequest} actions={add}>
                        {feed}
                    </DetailSection>
                )}
            </>
        );
    }
    return (
        <section
            data-ui="list-body"
            tabIndex={0}
            aria-label="Git history"
            className="min-h-0 flex-1 overflow-y-auto overscroll-contain focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
        >
            <div className="mx-auto grid w-full max-w-4xl min-w-0 grid-cols-1 gap-3 p-3 sm:p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-sm font-medium wrap-anywhere text-primary-200">
                        rajohan/homelab
                    </span>
                    {add}
                </div>
                {feed}
            </div>
        </section>
    );
}
