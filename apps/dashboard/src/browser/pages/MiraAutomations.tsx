import type { MiraAutomation, MiraSwitch } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    ConfirmDialog,
    DropdownMenu,
    EmptyState,
    ErrorNotice,
    InfiniteScrollTrigger,
    listContinuation,
    PageHeader,
    QueryStatus,
    readFailed,
    RetryNotice,
    SectionPanel,
    SectionViews,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
    CalendarClock,
    CalendarPlus,
    Clock,
    Code2,
    Pause,
    Pencil,
    Play,
    Plus,
    Trash2,
} from "lucide-react";
import { useState } from "react";

import { api } from "../api/client";
import { AutomationEditor } from "../features/mira/AutomationEditor";
import { AutomationRow } from "../features/mira/AutomationRow";
import { ImprovementPermission } from "../features/mira/ImprovementPermission";
import { MiraBrowserControl } from "../features/mira/MiraBrowserControl";
import { MiraDisableDialog } from "../features/mira/MiraDisableDialog";
import { MiraIntegrations } from "../features/mira/MiraIntegrations";
import { MiraRunHistory } from "../features/mira/MiraRunHistory";
import { MiraSkills } from "../features/mira/MiraSkills";
import { workSummary } from "../features/mira/modelChoices";
import { useAgents } from "../features/mira/useAgents";
import { useChatModels } from "../features/mira/useChatModels";
import { pauseDetails, useEnableControl } from "../features/mira/useEnableControl";
import { useOperation } from "../features/operations/useOperation";

/**
 * Manage Mira's schedules, deliberate pauses and one-off runs in the shared dashboard.
 * @returns Editable automation cards, global pause and durable execution history.
 */
export function MiraAutomations() {
    const [editing, setEditing] = useState<MiraAutomation | "new">();
    const [paused, setPaused] = useState<{ control: MiraSwitch; title: string }>();
    const [deleting, setDeleting] = useState<MiraAutomation>();
    const [history, setHistory] = useState<Pick<MiraAutomation, "id" | "title">>();
    const [coding, setCoding] = useState<MiraAutomation>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "automations"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.automations.list.query(pageParam ? { before: pageParam } : {}, {
                signal,
            }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        refetchInterval: 15_000,
    });
    const agents = useAgents();
    const models = useChatModels();
    const controls = useQuery({
        queryKey: ["operations", "mira", "controls"],
        queryFn: ({ signal }) => api.mira.controls.list.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const enable = useEnableControl();
    const presets = useOperation(() => api.mira.automations.presets.mutate());
    const remove = useOperation((automation: MiraAutomation) =>
        api.mira.automations.delete.mutate({
            id: automation.id,
            version: automation.version,
        })
    );
    const rows = query.data?.pages.flatMap((page) => page.rows) ?? [];
    const switches = controls.isSuccess ? controls.data : undefined;
    const global = switches?.find((control) => control.key === "autonomy");

    return (
        <div className="@container/automations flex min-h-0 flex-1 flex-col">
            <PageHeader
                icon={Clock}
                title="Automations"

                accessory={
                    global &&
                    !global.enabled && <Badge tone="neutral">Automatic work paused</Badge>
                }
                description={pauseDetails(global)}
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
                    <>
                        {readFailed(controls) && (
                            <RetryNotice query={controls} source="Automation controls" />
                        )}
                        {enable.variables?.key === "autonomy" && enable.error && (
                            <ErrorNotice error={enable.error} />
                        )}
                    </>
                }
                sections={[
                    {
                        id: "schedules",
                        list: true,
                        label: "Schedules",
                        content: (
                            <SectionPanel
                                icon={CalendarClock}
                                title="Schedules"
                                actions={
                                    <Button
                                        size="sm"
                                        aria-label="New automation"
                                        onClick={() => setEditing("new")}
                                        icon={Plus}
                                    >
                                        <span>
                                            New
                                            <span className="hidden @min-[21rem]/section-header:inline">
                                                {" "}
                                                automation
                                            </span>
                                        </span>
                                    </Button>
                                }
                            >
                                {!query.isFetchNextPageError && (
                                    <QueryStatus
                                        query={query}
                                        label="Loading automations…"
                                    />
                                )}
                                {query.isSuccess && rows.length === 0 && (
                                    <EmptyState
                                        icon={CalendarClock}
                                        title="No schedules yet"
                                        description="Add daily summaries, dashboard improvement, heartbeat and memory routines. All start paused."
                                        action={
                                            <Button
                                                icon={CalendarPlus}
                                                variant="secondary"
                                                busy={presets.isPending}
                                                onClick={() => presets.mutate(undefined)}
                                            >
                                                Add Mira schedules
                                            </Button>
                                        }
                                    />
                                )}
                                {presets.error && <ErrorNotice error={presets.error} />}
                                {rows.length > 0 && (
                                    <ul className="divide-y divide-primary-700/70">
                                        {rows.map((automation) => {
                                            const control = switches?.find(
                                                (item) =>
                                                    item.key ===
                                                    `automation:${automation.id}`
                                            );
                                            return (
                                                <AutomationRow
                                                    key={automation.id}
                                                    automation={automation}
                                                    control={control}
                                                    active={!!global?.enabled}
                                                    onHistory={() => {
                                                        setHistory({
                                                            id: automation.id,
                                                            title: automation.title,
                                                        });
                                                        globalThis.location.hash =
                                                            "automation-history";
                                                    }}
                                                    agent={agents.data?.find(
                                                        (agent) =>
                                                            agent.id ===
                                                            automation.settings.agent
                                                    )}
                                                    assignment={workSummary(
                                                        automation.settings,
                                                        agents.data,
                                                        models.data
                                                    )}
                                                    enableError={
                                                        enable.variables?.key ===
                                                        control?.key
                                                            ? enable.error
                                                            : null
                                                    }
                                                    menu={
                                                        <DropdownMenu
                                                            label={`Actions for ${automation.title}`}
                                                            actions={[
                                                                {
                                                                    id: "edit",
                                                                    label: "Edit",
                                                                    icon: Pencil,
                                                                    onSelect: () =>
                                                                        setEditing(
                                                                            automation
                                                                        ),
                                                                },
                                                                ...(automation.kind ===
                                                                "improvement"
                                                                    ? [
                                                                          {
                                                                              id: "coding",
                                                                              label: "Code permissions",
                                                                              icon: Code2,
                                                                              onSelect:
                                                                                  () =>
                                                                                      setCoding(
                                                                                          automation
                                                                                      ),
                                                                          },
                                                                      ]
                                                                    : []),
                                                                ...(control
                                                                    ? [
                                                                          {
                                                                              id: "enabled",
                                                                              label: control.enabled
                                                                                  ? "Pause"
                                                                                  : "Enable",
                                                                              icon: control.enabled
                                                                                  ? Pause
                                                                                  : Play,
                                                                              disabled:
                                                                                  enable.isPending,
                                                                              onSelect:
                                                                                  () =>
                                                                                      control.enabled
                                                                                          ? setPaused(
                                                                                                {
                                                                                                    control,
                                                                                                    title: automation.title,
                                                                                                }
                                                                                            )
                                                                                          : enable.mutate(
                                                                                                control
                                                                                            ),
                                                                          },
                                                                      ]
                                                                    : []),
                                                                {
                                                                    id: "delete",
                                                                    label: "Delete",
                                                                    icon: Trash2,
                                                                    danger: true,
                                                                    onSelect: () =>
                                                                        setDeleting(
                                                                            automation
                                                                        ),
                                                                },
                                                            ]}
                                                        />
                                                    }
                                                />
                                            );
                                        })}
                                    </ul>
                                )}
                                <InfiniteScrollTrigger
                                    itemCount={query.data?.pages.length ?? 0}
                                    {...listContinuation(
                                        query,
                                        "Loading more automations…",
                                        "next"
                                    )}
                                />
                            </SectionPanel>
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
                        id: "integrations",
                        label: "Integrations",
                        content: <MiraIntegrations controls={switches} />,
                    },
                    {
                        id: "browser",
                        label: "Browser",
                        content: (
                            <MiraBrowserControl
                                controls={switches}
                                loading={controls.isPending && !readFailed(controls)}
                            />
                        ),
                    },
                    { id: "skills", label: "Skills", content: <MiraSkills /> },
                ]}
            />
            {editing && (
                <AutomationEditor
                    automation={editing === "new" ? undefined : editing}
                    onClose={() => setEditing(undefined)}
                />
            )}
            {paused && (
                <MiraDisableDialog {...paused} onClose={() => setPaused(undefined)} />
            )}
            {coding && (
                <ImprovementPermission
                    automation={coding}
                    onClose={() => setCoding(undefined)}
                />
            )}
            {deleting && (
                <ConfirmDialog
                    title="Delete automation"
                    description="Stop future and queued runs. A running invocation can be stopped separately."
                    confirmLabel="Delete automation"
                    onClose={() => setDeleting(undefined)}
                    onConfirm={async () => {
                        await remove.mutateAsync(deleting);
                        setDeleting(undefined);
                    }}
                >
                    <p className="text-sm font-semibold wrap-anywhere">
                        {deleting.title}
                    </p>
                </ConfirmDialog>
            )}
        </div>
    );
}
