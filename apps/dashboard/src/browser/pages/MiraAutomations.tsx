import type { MiraAutomation, MiraSwitch } from "@homelab/contracts/mira";
import {
    Button,
    ErrorNotice,
    Notice,
    PageHeader,
    readFailed,
    RetryNotice,
    SectionViews,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useSearch } from "@tanstack/react-router";
import { Clock, Pause, Play } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { api } from "../api/client";
import { MaintenanceWindows } from "../features/calendar/MaintenanceWindows";
import { isInvestigation } from "../features/mira/automationSchedule";
import { AutomationSchedules } from "../features/mira/AutomationSchedules";
import { MiraBrowserControl } from "../features/mira/MiraBrowserControl";
import { MiraDashboardAccess } from "../features/mira/MiraDashboardAccess";
import { MiraDisableDialog } from "../features/mira/MiraDisableDialog";
import { MiraIntegrations } from "../features/mira/MiraIntegrations";
import { MiraRunHistory } from "../features/mira/MiraRunHistory";
import { MiraSkills } from "../features/mira/MiraSkills";
import { pauseDetails, useEnableControl } from "../features/mira/useEnableControl";
import { automationLocation } from "../features/operations/inventoryLocation";

/**
 * Manage Mira's schedules, deliberate pauses and one-off runs in the shared dashboard.
 * @returns Searchable schedules, global pause and durable execution history.
 */
export function MiraAutomations() {
    const [paused, setPaused] = useState<{ control: MiraSwitch; title: string }>();
    const { trigger } = v.parse(
        automationLocation,
        useSearch({ from: "/mira-automations" })
    );
    const preset = trigger && isInvestigation(trigger) ? trigger : undefined;
    const [history, setHistory] = useState<Pick<MiraAutomation, "id" | "title">>();
    const controls = useQuery({
        queryKey: ["operations", "mira", "controls"],
        queryFn: ({ signal }) => api.mira.controls.list.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const enable = useEnableControl();
    const switches = controls.isSuccess ? controls.data : undefined;
    const global = switches?.find((control) => control.key === "autonomy");

    const stateError = enable.variables?.key === "autonomy" && enable.error;
    const showNotice = (global && !global.enabled) || readFailed(controls) || stateError;
    return (
        <div className="@container/automations flex min-h-0 flex-1 flex-col">
            <PageHeader
                icon={Clock}
                title="Automations"
                actions={
                    global && (
                        <Button
                            variant="secondary"
                            size="sm"
                            icon={global.enabled ? Pause : Play}
                            aria-label={
                                global.enabled
                                    ? "Pause automatic work"
                                    : "Resume automatic work"
                            }
                            title={
                                global.enabled
                                    ? "Pause automatic work"
                                    : "Resume automatic work"
                            }
                            busy={
                                enable.isPending && enable.variables?.key === "autonomy"
                            }
                            onClick={() =>
                                global.enabled
                                    ? setPaused({
                                          control: global,
                                          title: "automatic work",
                                      })
                                    : enable.mutate(global)
                            }
                        >
                            <span className="hidden @min-[21rem]/automations:inline @min-[32rem]/automations:hidden">
                                {global.enabled ? "Pause all" : "Resume all"}
                            </span>
                            <span className="hidden @min-[32rem]/automations:inline">
                                {global.enabled
                                    ? "Pause automatic work"
                                    : "Resume automatic work"}
                            </span>
                        </Button>
                    )
                }
            />
            <SectionViews
                label="Automation sections"
                notice={
                    showNotice && (
                        <div className="space-y-3 pb-3 empty:hidden">
                            {global && !global.enabled && (
                                <Notice tone="neutral">
                                    <span className="font-medium text-primary-100">
                                        Automatic work paused
                                    </span>
                                    {pauseDetails(global) && (
                                        <span className="block wrap-anywhere">
                                            {pauseDetails(global)}
                                        </span>
                                    )}
                                </Notice>
                            )}
                            {readFailed(controls) && (
                                <RetryNotice
                                    query={controls}
                                    source="Automation controls"
                                />
                            )}
                            {stateError && <ErrorNotice error={stateError} />}
                        </div>
                    )
                }
                sections={[
                    {
                        id: "schedules",
                        list: true,
                        label: "Schedules",
                        content: (
                            <AutomationSchedules
                                key={preset ?? "all"}
                                preset={preset}
                                controls={switches}
                                onHistory={(automation) => {
                                    setHistory({
                                        id: automation.id,
                                        title: automation.title,
                                    });
                                    globalThis.location.hash = "automation-history";
                                }}
                            />
                        ),
                    },
                    {
                        id: "automation-history",
                        list: true,
                        label: "Run history",
                        content: (
                            <MiraRunHistory
                                key={history?.id}
                                {...(history && { automation: history })}
                                onClear={() => setHistory(undefined)}
                            />
                        ),
                    },
                    {
                        id: "maintenance-windows",
                        list: true,
                        label: "Maintenance",
                        content: <MaintenanceWindows />,
                    },
                    {
                        id: "integrations",
                        list: true,
                        label: "Integrations",
                        content: <MiraIntegrations controls={switches} />,
                    },
                    {
                        id: "mira-access",
                        list: true,
                        label: "Mira access",
                        content: <MiraDashboardAccess />,
                    },
                    {
                        id: "browser",
                        list: true,
                        label: "Browser",
                        content: (
                            <MiraBrowserControl
                                controls={switches}
                                loading={controls.isPending && !readFailed(controls)}
                            />
                        ),
                    },
                    {
                        id: "skills",
                        list: true,
                        label: "Skills",
                        content: <MiraSkills />,
                    },
                ]}
            />
            {paused && (
                <MiraDisableDialog {...paused} onClose={() => setPaused(undefined)} />
            )}
        </div>
    );
}
