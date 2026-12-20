import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Button,
    EmptyState,
    ErrorNotice,
    InventoryToolbar,
    queryRefresh,
    QueryStatus,
    readFailed,
    RetryNotice,
    ScrollList,
    Select,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { CircleHelp, MonitorCog, RotateCw, Server } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { InventoryFilters } from "../operations/InventoryFilters";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { RestartBatchDialog } from "./RestartBatchDialog";
import { RestartDialog } from "./RestartDialog";
import { RestartHostGroup } from "./RestartHostGroup";
import {
    type RequirementFilter,
    restartGroups,
    type RestartLocationFilter,
    type RestartPlan,
    restartWorkload,
    sameRestartBatch,
} from "./restartNavigation";
import { restartPlansQuery } from "./restartPlansQuery";

const targets = [
    { value: "all", label: "All targets" },
    { value: "hosts", label: "Hosts" },
    { value: "services", label: "Services" },
    { value: "attention", label: "Needs attention", selected: "Attention" },
    { value: "required", label: "Required" },
    { value: "reboots", label: "Reboots due" },
    { value: "managed", label: "Dashboard services due", selected: "Dashboard due" },
    { value: "manual", label: "External services due", selected: "External due" },
    { value: "unknown", label: "Incomplete" },
    { value: "not-required", label: "Not required" },
] as const;

/** Review host and service restart controls independently of reported requirements.
 * @returns Per-host requirements, inspection controls and individually confirmed or grouped service restarts.
 */
export function MaintenancePanel() {
    const query = useQuery(restartPlansQuery);
    const plans = query.data ?? [];
    const workload = restartWorkload(plans);
    const batch = useQuery({
        queryKey: ["operations", "restart-batch"],
        queryFn: ({ signal }) => api.maintenance.batchStatus.query(undefined, { signal }),
        enabled: workload.eligible.length > 0,
        select: (status) => status?.phase === "waiting" || status?.phase === "running",
        ...queryRefresh("fast"),
        retry: false,
    });
    const [selected, setSelected] = useState<RestartPlan>();
    const [bulk, setBulk] = useState<ReturnType<typeof restartWorkload>>();
    const [search, setSearch] = useState("");
    const [requirement, setRequirement] = useState<RequirementFilter>("all");
    const [location, setLocation] = useState<RestartLocationFilter>("all");
    const hosts = plans.filter((plan) => plan.kind === "host").length;
    const focus = (next: RequirementFilter) => {
        setRequirement(requirement === next && location === "all" ? "all" : next);
        setLocation("all");
    };
    const groups = restartGroups(plans, search, requirement, location);
    const batchBlocked = !query.isSuccess || !batch.isSuccess || batch.data;
    const filtered = search.trim() !== "" || location !== "all" || requirement !== "all";
    const visible = filtered
        ? new Set(groups.flatMap((group) => group.plans.map((plan) => plan.target)))
        : null;
    const showBatch = workload.eligible.some(
        (plan) => !visible || visible.has(plan.target)
    );
    const refresh = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    return (
        <>
            <InventoryToolbar
                title="Restarts"
                icon={RotateCw}
                primary={
                    showBatch && (
                        <Button
                            variant="secondary"
                            icon={RotateCw}
                            className="@max-[20rem]/inventory-tools:px-3 @max-[17rem]/inventory-tools:px-2 @max-[17rem]/inventory-tools:text-xs @max-[17rem]/inventory-tools:[&>svg]:hidden"
                            disabled={batchBlocked}
                            onClick={() => setBulk(workload)}
                        >
                            Restart services ({workload.eligible.length})
                        </Button>
                    )
                }
            >
                <QueryStatus query={query} label="Loading restart status…" />
                {refresh.isError && <ErrorNotice error={refresh.error} />}
                {query.isSuccess && plans.length === 0 && !refresh.error && (
                    <EmptyState message="No hosts are configured for restart monitoring." />
                )}
                {plans.length > 0 && (
                    <>
                        <InventoryFilters<RequirementFilter>
                            label="Filter restart targets"
                            value={requirement}
                            onChange={focus}
                            items={[
                                {
                                    id: "hosts",
                                    label: "Hosts",
                                    icon: Server,
                                    count: hosts,
                                    hint: "All configured host reboots",
                                },
                                {
                                    id: "services",
                                    label: "Services",
                                    icon: MonitorCog,
                                    count: plans.length - hosts,
                                    hint: "All configured and reported services",
                                },
                                {
                                    id: "required",
                                    label: "Required",
                                    icon: RotateCw,
                                    count: workload.required.length,
                                    tone: "warning",
                                    hint: "Reported host reboots and service restarts",
                                },
                                {
                                    id: "unknown",
                                    label: "Incomplete",
                                    icon: CircleHelp,
                                    count: workload.incomplete.length,
                                    tone: "warning",
                                    hint: "Targets with incomplete checks",
                                },
                            ]}
                        />
                        <div className="@container/restarts">
                            <div className="grid gap-2 @min-[17rem]/restarts:grid-cols-2 @min-[52rem]/restarts:grid-cols-[minmax(0,1fr)_12rem_12rem]">
                                <ViewSearch
                                    views={{
                                        section: "restarts",
                                        choices: {
                                            requirement: choice(
                                                requirement,
                                                targets.map(({ value }) => value),
                                                setRequirement
                                            ),
                                            location: choice(
                                                location,
                                                ["all", "dashboard", "external"],
                                                setLocation
                                            ),
                                        },
                                    }}
                                    className="@min-[17rem]/restarts:col-span-2 @min-[52rem]/restarts:col-span-1"
                                    label="Search restart targets"
                                    placeholder="Host or service…"
                                    value={search}
                                    maxLength={160}
                                    onChange={setSearch}
                                />
                                <Select<RequirementFilter>
                                    label="Restart targets"
                                    value={requirement}
                                    onChange={(choice) => {
                                        setRequirement(choice);
                                        if (choice === "managed" || choice === "manual")
                                            setLocation("all");
                                    }}
                                    options={targets}
                                />
                                <Select<RestartLocationFilter>
                                    label="Restart location"
                                    value={location}
                                    onChange={(choice) => {
                                        setLocation(choice);
                                        if (
                                            (choice === "dashboard" &&
                                                requirement === "manual") ||
                                            (choice === "external" &&
                                                requirement === "managed")
                                        )
                                            setRequirement("required");
                                    }}
                                    options={[
                                        {
                                            value: "all",
                                            label: "All locations",
                                            selected: "All locations",
                                        },
                                        { value: "dashboard", label: "Dashboard" },
                                        {
                                            value: "external",
                                            label: "Outside dashboard",
                                            selected: "External",
                                        },
                                    ]}
                                />
                            </div>
                        </div>
                    </>
                )}
                {showBatch && readFailed(batch) && (
                    <RetryNotice query={batch} source="Restart batch status" />
                )}

                {plans.length > 0 && groups.length === 0 && (
                    <EmptyState
                        message={
                            (requirement === "attention" || requirement === "required") &&
                            location === "all" &&
                            !search.trim()
                                ? "No host or service restarts are required."
                                : "No targets match these filters."
                        }
                    />
                )}
            </InventoryToolbar>
            {groups.length > 0 && (
                <ScrollList
                    key={JSON.stringify([
                        search.trim().toLowerCase(),
                        requirement,
                        location,
                    ])}
                    label="Restart targets"
                    rows={groups}
                    getKey={(group) => group.host.id}
                    framed
                    className="rounded-none border-0 bg-surface-panel"
                    renderItem={(group) => (
                        <RestartHostGroup
                            group={group}
                            overview={!filtered}
                            refreshAction={
                                refresh.isPending ? refresh.variables?.action : undefined
                            }
                            stale={query.isError}
                            onRefresh={(plan) =>
                                void refresh
                                    .mutateAsync({
                                        action: `maintenance.inspect.${plan.inspectTarget}`,
                                        requestId: crypto.randomUUID(),
                                    })
                                    .catch(() => {})
                            }
                            onRestart={setSelected}
                        />
                    )}
                />
            )}
            {selected && (
                <RestartDialog
                    plan={selected}
                    current={
                        query.isSuccess &&
                        plans.some(
                            (plan) =>
                                plan.target === selected.target &&
                                plan.revision === selected.revision &&
                                plan.allowed &&
                                !plan.external &&
                                plan.required === selected.required
                        )
                    }
                    onClose={() => setSelected(undefined)}
                />
            )}
            {bulk && (
                <RestartBatchDialog
                    workload={bulk}
                    hiddenCount={
                        visible
                            ? bulk.eligible.filter((plan) => !visible.has(plan.target))
                                  .length
                            : 0
                    }
                    current={
                        !batchBlocked &&
                        sameRestartBatch(bulk.eligible, workload.eligible)
                    }
                    onClose={() => setBulk(undefined)}
                />
            )}
        </>
    );
}
