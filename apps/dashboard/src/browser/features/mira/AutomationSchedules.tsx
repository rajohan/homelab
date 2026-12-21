import type { MiraAutomation, MiraSwitch } from "@homelab/contracts/mira";
import type { TableSort } from "@homelab/contracts/tableSort";
import {
    Button,
    ConfirmDialog,
    DropdownMenu,
    EmptyState,
    ErrorNotice,
    Inspector,
    InventoryToolbar,
    listContinuation,
    queryRefresh,
    QueryStatus,
    ScrollList,
    SortControl,
    sortedListQuery,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
    CalendarClock,
    CalendarPlus,
    Clock,
    Layers,
    Pause,
    Plus,
    Zap,
} from "lucide-react";
import { useDeferredValue, useState } from "react";

import { api } from "../../api/client";
import { InventoryFilters } from "../operations/InventoryFilters";
import { useOperation } from "../operations/useOperation";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { AutomationDetails } from "./AutomationDetails";
import { AutomationEditor } from "./AutomationEditor";
import { AutomationRow } from "./AutomationRow";
import { automationSchedule, type Investigation } from "./automationSchedule";
import { ImprovementPermission } from "./ImprovementPermission";
import { MiraDisableDialog } from "./MiraDisableDialog";
import { workSummary } from "./modelChoices";
import { useAutomationActions } from "./useAutomationActions";
import { useFlows } from "./useFlows";
import { useWorkChoices } from "./useWorkChoices";

type View = "all" | "timed" | "events" | "paused";
const orderBy = [
    { value: "next", label: "Next run" },
    { value: "title", label: "Title" },
    { value: "trigger", label: "Trigger" },
];

const initialSort: TableSort = { id: "next", direction: "ascending" };

/** Browse time and event triggers without loading every saved prompt or running any of them.
 * @returns Live, searchable schedules, one inspector, and the operator's versioned confirmations.
 */
export function AutomationSchedules({
    preset,
    controls,
    onHistory,
}: {
    readonly preset?: Investigation | undefined;
    readonly controls: readonly MiraSwitch[] | undefined;
    readonly onHistory: (item: MiraAutomation) => void;
}) {
    const [view, setView] = useState<View>(preset ? "events" : "all");
    const specific = preset?.replaceAll("_", " ") ?? "";
    const [search, setSearch] = useState(specific);
    const [sort, setSort] = useState(initialSort);
    const term = useDeferredValue(search).trim();
    const query = useInfiniteQuery({
        ...sortedListQuery(["operations", "mira", "automations", view, term], sort),
        queryFn: ({ pageParam, signal }) =>
            api.mira.automations.list.query(
                {
                    ...(view !== "all" && { view }),
                    search: term,
                    sort,
                    ...(pageParam && { cursor: pageParam }),
                },
                { signal }
            ),
        refetchInterval: 15_000,
    });
    const { agents, catalog } = useWorkChoices();
    const { selected, select, actions, confirm, setConfirm, remove } =
        useAutomationActions(onHistory);
    const presets = useOperation(() => api.mira.automations.presets.mutate());
    const counts = query.data?.pages[0]?.counts;
    const stale = query.isRefetchError;
    const order = {
        sort,
        options: orderBy,
        onChange: setSort,
        initialSort,
    };
    const browse = term.length > 0 || view !== "all" || (counts?.all ?? 0) > 0;
    const switches = new Map(controls?.map((item) => [item.key, item]));
    // The scheduler can advance a definition across the page boundary between reads.
    const index = new Map(
        query.data?.pages.flatMap((page) =>
            page.rows.map((item) => [item.id, item] as const)
        )
    );
    const initial = selected && "inspect" in selected ? selected.inspect : undefined;
    const inspecting = initial?.id;
    const visible = inspecting ? index.get(inspecting) : undefined;
    // Only read the individual definition when the list no longer supplies it.
    // Keep the same inspector (and any open run) mounted during the handoff.
    const detachedId = visible ? undefined : inspecting;
    const detail = useQuery({
        queryKey: ["operations", "mira", "automations", "inspect", detachedId],
        enabled: !!detachedId,
        queryFn: async ({ signal }) => {
            if (!detachedId) return null;
            const result = await api.mira.automations.list.query(
                { id: detachedId },
                { signal }
            );
            return result.rows[0] ?? null;
        },
        gcTime: 0,
        ...queryRefresh("normal"),
    });
    const current = visible ?? (detail.data === undefined ? initial : detail.data);
    const directory = useFlows();
    function present(item: MiraAutomation, outdated = stale) {
        const pin =
            item.schedule.kind === "event" ? item.schedule.conditions?.flow : undefined;
        const flow = pin ? directory.data?.find((f) => f.id === pin.id) : undefined;
        const changed = !!pin && directory.isSuccess && flow?.version !== pin.version;
        const reading = automationSchedule(item, switches, outdated, changed);
        return {
            automation: item,
            reading,
            agent: agents.data?.find((agent) => agent.id === item.settings.agent),
            assignment: [
                workSummary(item.settings, agents.data, catalog.data),
                !changed && item.id !== inspecting && flow?.name,
            ]
                .filter(Boolean)
                .join(" · "),
            commands: actions(item, reading.control, outdated, changed),
        };
    }
    const close = () => select(undefined);
    const dismiss = () => setConfirm(undefined);
    return (
        <>
            <InventoryToolbar
                icon={CalendarClock}
                title="Schedules"
                search={
                    browse && (
                        <ViewSearch
                            views={{
                                section: "automations",
                                order,
                                choices: {
                                    scope: choice(
                                        view,
                                        ["all", "timed", "events", "paused"],
                                        setView
                                    ),
                                },
                            }}
                            label="Search schedules"
                            placeholder="Name or agent"
                            maxLength={160}
                            value={search}
                            onChange={(value) => {
                                close();
                                setSearch(value);
                            }}
                        />
                    )
                }
                order={browse && <SortControl label="schedules" {...order} />}
                primary={
                    <Button
                        size="sm"
                        aria-label="New automation"
                        title="New automation"
                        onClick={() => select({ edit: "new" })}
                        icon={Plus}
                        className="@max-[22rem]/inventory-tools:size-11 @max-[22rem]/inventory-tools:px-0"
                    >
                        <span className="@max-[22rem]/inventory-tools:hidden">
                            New
                            <span className="@max-[43rem]/inventory-tools:hidden">
                                {" "}
                                automation
                            </span>
                        </span>
                    </Button>
                }
            >
                {browse && (
                    <InventoryFilters<View>
                        label="Filter schedules"
                        compact
                        items={[
                            {
                                id: "all",
                                label: "All",
                                icon: Layers,
                                count: counts?.all ?? null,
                            },
                            {
                                id: "timed",
                                label: "Timed",
                                icon: Clock,
                                count: counts ? counts.all - counts.events : null,
                                tone: "info",
                            },
                            {
                                id: "events",
                                label: "Events",
                                icon: Zap,
                                count: counts?.events ?? null,
                                tone: "positive",
                            },
                            {
                                id: "paused",
                                label: "Paused",
                                icon: Pause,
                                count: counts?.paused ?? null,
                            },
                        ]}
                        value={view}
                        onChange={(next) => {
                            if (next !== view) close();
                            setView(next);
                        }}
                    />
                )}
            </InventoryToolbar>
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                {!query.isFetchNextPageError && (
                    <QueryStatus
                        query={query}
                        label="Loading automations…"
                        source="Schedules"
                    />
                )}
                {query.isSuccess &&
                    index.size === 0 &&
                    (counts?.all === 0 && !term && view === "all" ? (
                        <EmptyState
                            icon={CalendarClock}
                            title="No schedules yet"
                            description="Add daily summaries, dashboard improvement, heartbeat and memory routines. All start paused."
                            action={
                                <Button
                                    icon={CalendarPlus}
                                    className="max-[20rem]:px-2"
                                    variant="secondary"
                                    busy={presets.isPending}
                                    onClick={() => presets.mutate(undefined)}
                                >
                                    Add defaults
                                </Button>
                            }
                        />
                    ) : (
                        <EmptyState
                            icon={CalendarClock}
                            message="No matching schedules."
                        />
                    ))}
                {presets.error && <ErrorNotice error={presets.error} />}
            </div>
            <ScrollList
                framed
                className="rounded-none border-0 bg-transparent"
                label="Automation schedules"
                triggerPrefix="automation"
                rows={[...index.values()]}
                getKey={(item) => item.id}
                continuation={listContinuation(
                    query,
                    "Loading more automations…",
                    "next"
                )}
                renderItem={(item) => {
                    const { commands, ...row } = present(item);
                    return (
                        <AutomationRow
                            {...row}
                            selected={inspecting === item.id}
                            onSelect={() => select({ inspect: item })}
                            menu={
                                <DropdownMenu
                                    label={`Actions for ${item.title}`}
                                    actions={commands.menu}
                                />
                            }
                            feedback={
                                commands.error &&
                                inspecting !== item.id && (
                                    <ErrorNotice error={commands.error} />
                                )
                            }
                        />
                    );
                }}
            />
            {initial && current && (
                <AutomationDetails
                    key={current.id}
                    {...present(current, visible ? stale : !detail.isSuccess)}
                    onClose={close}
                />
            )}
            {initial && current === null && (
                <Inspector
                    title="Automation"
                    icon={CalendarClock}
                    returnTo="schedules"
                    onClose={close}
                >
                    <EmptyState message="This schedule is no longer available." />
                </Inspector>
            )}
            {selected && "edit" in selected && (
                <AutomationEditor
                    key={
                        selected.edit === "new"
                            ? "new"
                            : selected.edit.id + ":" + selected.edit.version
                    }
                    preset={
                        selected.edit === "new" && view === "events" && term === specific
                            ? preset
                            : undefined
                    }
                    automation={selected.edit === "new" ? undefined : selected.edit}
                    onCodeSaved={(automation) => {
                        // Both records start paused at revision one. A concurrent change
                        // makes the server reject this review instead of starting new work.
                        const key = "automation:" + automation.id;
                        const control =
                            selected.edit === "new"
                                ? {
                                      key,
                                      version: 1,
                                      enabled: false,
                                      reason: null,
                                      until: null,
                                  }
                                : switches.get(key);
                        setConfirm({
                            kind: "coding",
                            automation,
                            ...(control && !control.enabled && { resume: control }),
                        });
                    }}
                    onClose={close}
                />
            )}
            {confirm?.kind === "pause" && (
                <MiraDisableDialog
                    control={confirm.control}
                    title={confirm.title}
                    onClose={dismiss}
                />
            )}
            {confirm?.kind === "coding" && (
                <ImprovementPermission
                    automation={confirm.automation}
                    resume={confirm.resume}
                    onClose={dismiss}
                />
            )}
            {confirm?.kind === "delete" && (
                <ConfirmDialog
                    title="Delete automation"
                    description={confirm.automation.title}
                    confirmLabel="Delete"
                    onClose={dismiss}
                    onConfirm={async () => {
                        await remove.mutateAsync(confirm.automation);
                        if (confirm.automation.id === inspecting) close();
                        dismiss();
                    }}
                />
            )}
        </>
    );
}
