import type { MiraAgent, MiraAutomation, MiraSwitch } from "@homelab/contracts/mira";
import { describeDuration, describeSchedule } from "@homelab/contracts/operations";
import { Badge, Button, CatalogRow, ErrorNotice, Timestamp } from "@homelab/ui";
import { useNavigate } from "@tanstack/react-router";
import { CalendarClock, ChevronDown, History, Play, UserRound } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentPicture } from "./AgentPicture";
import { pauseDetails } from "./useEnableControl";

/** Keep each schedule's manual run and feedback local to its row.
 * @returns Schedule details, independent actions and a separate status area.
 */
export function AutomationRow({
    automation,
    control,
    active,
    assignment,
    agent,
    onHistory,
    menu,
    enableError,
}: {
    readonly automation: MiraAutomation;
    readonly control: MiraSwitch | undefined;
    readonly active: boolean;
    readonly assignment: string;
    readonly agent: MiraAgent | undefined;
    readonly onHistory: () => void;
    readonly menu: ReactNode;
    readonly enableError: Error | null;
}) {
    const navigate = useNavigate();
    const [expanded, setExpanded] = useState(false);
    // Reuse the request ID until the server confirms the run, even on network failure.
    const requestId = useRef<string | null>(null);
    const run = useOperation(async (version: number, signal) => {
        requestId.current ??= crypto.randomUUID();
        const result = await api.mira.automations.run.mutate(
            {
                id: automation.id,
                version,
                requestId: requestId.current,
            },
            { signal }
        );
        requestId.current = null;
        return result;
    });

    let cadence: ReactNode;
    if (automation.schedule.kind === "once")
        cadence = (
            <>
                Once <Timestamp value={automation.schedule.at} />
            </>
        );
    else if (automation.schedule.kind === "event")
        cadence = `Event · ${automation.schedule.event.replaceAll("_", " ")}`;
    else cadence = describeSchedule(automation.schedule);
    const next = active && control?.enabled && automation.nextRunAt;
    const pause = pauseDetails(control);
    const detailId = `schedule-${automation.id}`;
    return (
        <CatalogRow
            title={
                <button
                    type="button"
                    className="inline-flex min-h-8 max-w-full items-center gap-1 rounded text-left text-pretty wrap-anywhere text-primary-100 transition-colors hover:text-accent-300 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                    aria-expanded={expanded}
                    aria-controls={expanded ? detailId : undefined}
                    onClick={() => setExpanded(!expanded)}
                >
                    <span className="min-w-0 wrap-anywhere">{automation.title}</span>
                    <ChevronDown
                        aria-hidden="true"
                        size={16}
                        className={`shrink-0 text-primary-400 transition-transform motion-reduce:transition-none ${expanded ? "-scale-y-100" : ""}`}
                    />
                </button>
            }
            menu={menu}
            status={
                control && (
                    <Badge tone={control.enabled ? "positive" : "neutral"}>
                        {control.enabled ? "Enabled" : "Paused"}
                    </Badge>
                )
            }
            description={
                <div className="mt-1 grid gap-1.5 text-sm wrap-anywhere text-primary-300">
                    <p className="flex items-start gap-2">
                        <CalendarClock
                            size={16}
                            className="mt-0.5 shrink-0 text-primary-400"
                            aria-hidden="true"
                        />
                        <span className="flex min-w-0 flex-wrap gap-x-3 gap-y-1">
                            <span>{cadence}</span>
                            {next && automation.schedule.kind !== "once" && (
                                <span className="text-primary-400">
                                    Next <Timestamp value={next} />
                                </span>
                            )}
                            {control?.enabled &&
                                active &&
                                !next &&
                                automation.schedule.kind !== "event" && (
                                    <span className="text-primary-400">
                                        Not scheduled
                                    </span>
                                )}
                        </span>
                    </p>
                    <p className="flex min-w-0 items-start gap-2">
                        {agent || !automation.settings.agent ? (
                            <AgentPicture
                                agent={agent ?? "mira"}
                                size="xs"
                                className="mt-0.5"
                            />
                        ) : (
                            <UserRound
                                size={16}
                                className="mt-0.5 shrink-0"
                                aria-hidden="true"
                            />
                        )}
                        <span>{assignment}</span>
                    </p>
                    {pause && <p className="ps-6 text-primary-400">{pause}</p>}
                </div>
            }
            actions={
                <>
                    <Button
                        size="sm"
                        icon={History}
                        variant="ghost"
                        onClick={onHistory}
                        aria-label={`History for ${automation.title}`}
                    >
                        History
                    </Button>
                    <Button
                        aria-label={`Run now · ${automation.title}`}
                        size="sm"
                        variant="secondary"
                        icon={Play}
                        busy={run.isPending}
                        onClick={() =>
                            void run
                                .mutateAsync(automation.version)
                                .then((result) =>
                                    navigate({
                                        to: "/mira/$conversationId",
                                        params: { conversationId: result.conversationId },
                                    })
                                )
                                .catch(() => {})
                        }
                    >
                        Run now
                    </Button>
                </>
            }
            feedback={
                (run.error || enableError) && (
                    <>
                        {run.error && <ErrorNotice error={run.error} />}
                        {enableError && <ErrorNotice error={enableError} />}
                    </>
                )
            }
        >
            {expanded && (
                <div
                    id={detailId}
                    className="col-span-full min-w-0 space-y-2 rounded-lg bg-surface-empty p-3 text-sm wrap-anywhere text-primary-300"
                >
                    <p className="text-xs text-primary-400">
                        Run limit · {describeDuration(automation.budgetSeconds)}
                        {automation.schedule.kind === "cron" && (
                            <>
                                {" "}
                                · Cron <code>{automation.schedule.expression}</code>
                            </>
                        )}
                    </p>
                    {control &&
                        !control.enabled &&
                        control.version <= 1 &&
                        control.reason && <p>{control.reason}</p>}
                    <p className="max-h-64 overflow-y-auto whitespace-pre-wrap">
                        {automation.prompt}
                    </p>
                </div>
            )}
        </CatalogRow>
    );
}
