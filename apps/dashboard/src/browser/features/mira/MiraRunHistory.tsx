import type { MiraAutomation } from "@homelab/contracts/mira";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Button,
    EmptyState,
    InventoryToolbar,
    QueryStatus,
    Select,
    SortControl,
} from "@homelab/ui";
import { Bot, History, X } from "lucide-react";
import { useDeferredValue, useLayoutEffect, useRef, useState } from "react";

import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { AgentUsageButton } from "./AgentUsageButton";
import { MiraRunList } from "./MiraRunList";
import { useAgentRuns } from "./useAgentRuns";

const agentRunFields = [
    { value: "conversation", label: "Conversation" },
    { value: "state", label: "Status" },
    { value: "time", label: "Submitted" },
] as const;

const initialSort: TableSort = { id: "time", direction: "descending" };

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
    const [view, setView] = useState<"history" | "active">("history");
    const kind = onClear ? "automation" : "agent";
    const empty = view === "active" ? `No active ${kind} runs.` : `No ${kind} runs yet.`;
    const [sort, setSort] = useState(initialSort);
    const order = {
        sort,
        options: agentRunFields,
        onChange: setSort,
        initialSort,
    };
    const [search, setSearch] = useState("");
    const filter = useDeferredValue(search).trim();
    const opened = useRef<typeof automation>(undefined);
    const clear = useRef<HTMLButtonElement>(null);
    const { query, rows, continuation } = useAgentRuns(view, sort, {
        search: filter,
        ...(onClear && { automationsOnly: true }),
        ...(automation ? { automationId: automation.id } : {}),
    });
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
        <>
            <InventoryToolbar
                icon={onClear ? History : Bot}
                title={onClear ? "Run history" : "Agent runs"}
                primary={onClear ? undefined : <AgentUsageButton from="runs" />}
                filter={
                    <Select
                        label={onClear ? "Automation run filter" : "Agent run filter"}
                        value={view}
                        options={[
                            { value: "history", label: "All runs" },
                            { value: "active", label: "Active runs" },
                        ]}
                        onChange={setView}
                    />
                }
                search={
                    <ViewSearch
                        views={{
                            section: onClear ? "automationRuns" : "agentRuns",
                            order,
                            choices: {
                                scope: choice(view, ["history", "active"], setView),
                            },
                        }}
                        label={onClear ? "Search automation runs" : "Search agent runs"}
                        placeholder="Run or status"
                        maxLength={160}
                        value={search}
                        onChange={setSearch}
                    />
                }
                order={
                    <SortControl
                        label={onClear ? "automation runs" : "Agent runs"}
                        {...order}
                    />
                }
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
            </InventoryToolbar>
            <div className="p-4 empty:hidden sm:p-5">
                {query.isSuccess && rows.length === 0 && (
                    <EmptyState message={filter ? "No matching runs." : empty} />
                )}
                {rows.length === 0 && <QueryStatus query={query} label="Loading runs…" />}
            </div>
            {rows.length > 0 && (
                <MiraRunList
                    automationsOnly={!!onClear}
                    rows={rows}
                    stale={query.isRefetchError}
                    continuation={continuation}
                />
            )}
        </>
    );
}
