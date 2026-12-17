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
import { CircleHelp, Hand, MonitorCog, RotateCw, Server } from "lucide-react";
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

/** Review pending service and host restarts across the fleet.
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
    const [requirement, setRequirement] = useState<RequirementFilter>("attention");
    const [location, setLocation] = useState<RestartLocationFilter>("all");
    const incomplete = workload.incompleteHosts;
    const focus = (next: RequirementFilter) => {
        setRequirement(requirement === next && location === "all" ? "attention" : next);
        setLocation("all");
    };
    const groups = restartGroups(plans, search, requirement, location);
    const batchBlocked = !query.isSuccess || !batch.isSuccess || batch.data;
    const filtered =
        search.trim() !== "" || location !== "all" || requirement !== "attention";
    const visible =
        filtered && bulk
            ? new Set(groups.flatMap((group) => group.plans.map((plan) => plan.target)))
            : null;
    const refresh = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    const clear = query.isSuccess && plans.length > 0 && !filtered;
    return (
        <>
            <InventoryToolbar
                title="Restarts"
                icon={RotateCw}
                actions={
                    workload.eligible.length > 0 && (
                        <Button
                            variant="secondary"
                            disabled={batchBlocked}
                            onClick={() => setBulk(workload)}
                        >
                            <RotateCw className="size-4" aria-hidden="true" />
                            {workload.eligible.length === workload.dashboard.length
                                ? `Restart all services (${workload.eligible.length})`
                                : `Restart available (${workload.eligible.length})`}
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
                            label="Filter reported restarts"
                            value={requirement}
                            onChange={focus}
                            items={[
                                {
                                    id: "managed",
                                    label: "Managed",
                                    icon: MonitorCog,
                                    count: workload.dashboard.length,
                                    tone: "warning",
                                    hint: "Service restarts managed in the dashboard",
                                },
                                {
                                    id: "manual",
                                    label: "Manual",
                                    icon: Hand,
                                    count: workload.manual.length,
                                    tone: "warning",
                                    hint: "Service restarts that require manual work",
                                },
                                {
                                    id: "reboots",
                                    label: "Reboots",
                                    icon: Server,
                                    count: workload.reboots.length,
                                    tone: "warning",
                                    hint: "Hosts reporting a required reboot",
                                },
                                {
                                    id: "unknown",
                                    label: "Incomplete",
                                    icon: CircleHelp,
                                    count: incomplete.length,
                                    tone: "warning",
                                    hint: "Hosts with incomplete checks",
                                },
                            ]}
                        />
                        <div className="@container/restarts">
                            <div className="grid gap-2 @min-[19rem]/restarts:grid-cols-[minmax(0,1fr)_minmax(0,1fr)] @min-[52rem]/restarts:grid-cols-[minmax(0,1fr)_12rem_12rem]">
                                <ViewSearch
                                    views={{
                                        section: "restarts",
                                        choices: {
                                            requirement: choice(
                                                requirement,
                                                [
                                                    "attention",
                                                    "all",
                                                    "required",
                                                    "managed",
                                                    "manual",
                                                    "reboots",
                                                    "unknown",
                                                    "not-required",
                                                ],
                                                setRequirement
                                            ),
                                            location: choice(
                                                location,
                                                ["all", "dashboard", "external"],
                                                setLocation
                                            ),
                                        },
                                    }}
                                    className="@min-[19rem]/restarts:col-span-2 @min-[52rem]/restarts:col-span-1"
                                    label="Search restart targets"
                                    placeholder="Host or service…"
                                    value={search}
                                    maxLength={160}
                                    onChange={setSearch}
                                />
                                <Select<RequirementFilter>
                                    label="Restart requirement"
                                    value={requirement}
                                    onChange={(choice) => {
                                        setRequirement(choice);
                                        if (choice === "managed" || choice === "manual")
                                            setLocation("all");
                                    }}
                                    options={[
                                        {
                                            value: "attention",
                                            label: "Needs attention",
                                            selected: "Attention",
                                        },
                                        {
                                            value: "all",
                                            label: "All statuses",
                                            selected: "All",
                                        },
                                        { value: "required", label: "Required" },
                                        {
                                            value: "managed",
                                            label: "Managed services",
                                            selected: "Managed",
                                        },
                                        {
                                            value: "manual",
                                            label: "Manual services",
                                            selected: "Manual",
                                        },
                                        {
                                            value: "reboots",
                                            label: "Host reboots",
                                            selected: "Reboots",
                                        },
                                        { value: "unknown", label: "Incomplete" },
                                        { value: "not-required", label: "Not required" },
                                    ]}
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
                                            label: "Manual only",
                                            selected: "Manual",
                                        },
                                    ]}
                                />
                            </div>
                        </div>
                    </>
                )}
                {workload.eligible.length > 0 && readFailed(batch) && (
                    <RetryNotice query={batch} source="Restart batch status" />
                )}

                {plans.length > 0 && groups.length === 0 && (
                    <EmptyState
                        message={
                            clear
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
                    className="rounded-none border-0 bg-transparent"
                    renderItem={(group) => (
                        <RestartHostGroup
                            group={group}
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
