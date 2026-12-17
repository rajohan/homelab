import type { MiraAutomation } from "@homelab/contracts/mira";
import type { TableSort } from "@homelab/contracts/tableSort";
import { Button, EmptyState, QueryStatus, SearchInput, SectionPanel } from "@homelab/ui";
import { Bot, History, X } from "lucide-react";
import { useDeferredValue, useLayoutEffect, useRef, useState } from "react";

import { MiraRunList } from "./MiraRunList";
import { useAgentRuns } from "./useAgentRuns";

/** Keep Jobs complete while limiting Automations to scheduled and manual invocations.
 * @returns Searchable run outcomes, stop controls and conversation links.
 */
export function MiraRunHistory({
    automation,
    onClear,
}: {
    readonly automation?: Pick<MiraAutomation, "id" | "title">;
    /** Only the Automations page can switch back to all schedules. */
    readonly onClear?: () => void;
}) {
    const empty = onClear ? "No automation runs yet." : "No agent runs yet.";
    const [sort, setSort] = useState<TableSort | null>(null);
    const [search, setSearch] = useState("");
    const filter = useDeferredValue(search).trim();
    const opened = useRef<typeof automation>(undefined);
    const clear = useRef<HTMLButtonElement>(null);
    const { query, rows, continuation } = useAgentRuns(
        onClear ? "automations" : "history",
        sort,
        {
            search: filter,
            ...(automation ? { automationId: automation.id } : {}),
        }
    );
    // The schedule shortcut crosses sections. Bring the selected filter into
    // view, including when a previous visit left history scrolled far down.
    useLayoutEffect(() => {
        if (automation && opened.current !== automation && clear.current) {
            opened.current = automation;
            const section = clear.current.closest('[data-ui="section-body"]');
            if (section) section.scrollTop = 0;
            clear.current.focus({ preventScroll: true });
        }
    }, [automation]);
    return (
        <SectionPanel
            listSort
            icon={onClear ? History : Bot}
            title={onClear ? "Run history" : "Agent runs"}
        >
            {automation && (
                <Button
                    ref={clear}
                    variant="secondary"
                    size="sm"
                    className="max-w-full self-start whitespace-normal"
                    aria-label={`Show all schedules, clear ${automation.title}`}
                    onClick={onClear}
                >
                    <span className="min-w-0 text-left wrap-anywhere">
                        {automation.title}
                    </span>
                    <X size={16} className="shrink-0" aria-hidden="true" />
                </Button>
            )}
            <SearchInput
                label={onClear ? "Search automation runs" : "Search agent runs"}
                placeholder="Search runs or status"
                maxLength={160}
                value={search}
                onChange={setSearch}
            />
            {query.isSuccess && rows.length === 0 && (
                <EmptyState message={filter ? "No matching runs." : empty} />
            )}
            {rows.length === 0 && <QueryStatus query={query} label="Loading runs…" />}
            {rows.length > 0 && (
                <MiraRunList
                    rows={rows}
                    sort={sort}
                    onSortChange={setSort}
                    continuation={continuation}
                />
            )}
        </SectionPanel>
    );
}
