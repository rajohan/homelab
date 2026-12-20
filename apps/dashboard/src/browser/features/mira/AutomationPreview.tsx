import type { MiraAutomation, MiraSchedule } from "@homelab/contracts/mira";
import { Badge, Button, Notice, queryRefresh, QueryStatus, Timestamp } from "@homelab/ui";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowRight, CalendarClock, FlaskConical, Waypoints } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { AutomationSample } from "./AutomationSample";
import {
    automationEvents,
    isInvestigation,
    operationsEvents,
} from "./automationSchedule";
import { InvestigationFlow } from "./InvestigationFlow";

const severityLabel = {
    info: "Any severity",
    warning: "Warning or higher",
    error: "Error",
};
type ForecastInput = Parameters<typeof api.mira.automations.preview.query>[0];
export type Sample = NonNullable<ForecastInput["sample"]>;

/** Show upcoming Oslo occurrences and test a synthetic event against the scheduler.
 * @param props - Unsaved schedule or a current saved definition. No prompt or attachment is sent.
 * @returns A read-only forecast and opt-in simulator, separate from Run now. */
export function AutomationPreview({
    schedule,
    saved,
}: {
    readonly schedule: MiraSchedule;
    readonly saved?: MiraAutomation | undefined;
}) {
    const [anchor] = useState(() => new Date().toISOString());
    const [testing, setTesting] = useState(false);
    const [tested, setTested] = useState<{ sample: Sample; first: string | undefined }>();
    const probe = tested?.sample;
    const request: ForecastInput = {
        schedule,
        ...(saved ? { saved: { id: saved.id, version: saved.version } } : { anchor }),
    };
    const query = useQuery({
        queryKey: ["operations", "mira", "preview", request, probe],
        queryFn: ({ signal }) =>
            api.mira.automations.preview.query(
                { ...request, ...(probe ? { sample: probe } : {}) },
                { signal }
            ),
        retry: false,
        ...queryRefresh("normal"),
        // A wall-clock transition does not need a worker event. Wake near the
        // next occurrence, with the normal cadence as a clock-skew fallback.
        refetchInterval: ({ state }) => {
            const next = state.data?.upcoming[0];
            const interval = queryRefresh("normal").refetchInterval;
            const delay = next ? Date.parse(next) - Date.now() : 0;
            return delay > 0 ? Math.min(interval, Math.max(1000, delay + 250)) : interval;
        },
        gcTime: 0,
        placeholderData: keepPreviousData,
    });
    const result = query.isError ? undefined : query.data;
    const times = result?.upcoming ?? [];
    const event = schedule.kind === "event";
    const resource =
        event && isInvestigation(schedule.event)
            ? operationsEvents[schedule.event]
            : null;
    const blocked = (result?.blockers.length ?? 0) > 0;
    const outcome =
        query.isPlaceholderData || (probe?.kind === "clock" && tested?.first !== times[0])
            ? undefined
            : result?.outcome;
    const test = (sample: Sample | undefined) => {
        if (sample && JSON.stringify(probe) === JSON.stringify(sample))
            void query.refetch();
        setTested(sample ? { sample, first: times[0] } : undefined);
    };
    return (
        <section className="@container/preview space-y-3" aria-label="Automation preview">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2 text-sm font-medium">
                    <CalendarClock
                        size={16}
                        aria-hidden="true"
                        className="shrink-0 text-accent-300"
                    />
                    {event ? "Event preview" : "Upcoming times"}
                </div>
                <Button
                    variant="secondary"
                    size="sm"
                    disabled={!testing && (!result || (!event && times.length === 0))}
                    icon={FlaskConical}
                    aria-expanded={testing}
                    onClick={() => {
                        setTesting(!testing);
                        setTested(undefined);
                    }}
                >
                    {testing ? "Close test" : "Test trigger"}
                </Button>
            </div>
            <QueryStatus query={query} label="Checking this trigger…" />
            {result && (
                <>
                    {event && (
                        <p className="text-sm text-primary-300">
                            {automationEvents[schedule.event].sample}
                        </p>
                    )}
                    {times.length > 0 && (
                        <ol className="grid min-w-0 gap-1.5 @min-[27rem]/preview:grid-cols-3">
                            {times.map((time, i) => (
                                <li
                                    key={time}
                                    className="flex items-center gap-2 rounded-lg bg-primary-800/60 p-2 text-xs tabular-nums"
                                >
                                    <span className="grid size-5 shrink-0 place-content-center rounded-full bg-accent-400/10 font-semibold text-accent-300">
                                        {i + 1}
                                    </span>
                                    <Timestamp value={time} />
                                </li>
                            ))}
                        </ol>
                    )}
                    {!event && times.length === 0 && (
                        <p className="text-sm text-primary-400">No future occurrence.</p>
                    )}
                    {times.length > 0 &&
                        Intl.DateTimeFormat().resolvedOptions().timeZone !==
                            "Europe/Oslo" && (
                            <p className="text-xs text-primary-400">
                                Times shown in{" "}
                                {Intl.DateTimeFormat().resolvedOptions().timeZone}. Daily
                                and cron schedules follow Oslo time.
                            </p>
                        )}
                    {event && schedule.conditions && (
                        <div className="flex flex-wrap gap-1.5 text-xs">
                            <Badge>{schedule.conditions.target || "All resources"}</Badge>
                            {schedule.conditions.minimumSeverity && (
                                <Badge>
                                    {severityLabel[schedule.conditions.minimumSeverity]}
                                </Badge>
                            )}
                            {schedule.conditions.thresholdPercent !== null && (
                                <Badge>≥ {schedule.conditions.thresholdPercent}%</Badge>
                            )}
                            {schedule.conditions.delayMinutes > 0 && (
                                <Badge>
                                    {schedule.conditions.delayMinutes} min delay
                                </Badge>
                            )}
                            {schedule.conditions.cooldownMinutes > 0 && (
                                <Badge>
                                    {schedule.conditions.cooldownMinutes} min between runs
                                </Badge>
                            )}
                            <Badge tone="neutral">Read only</Badge>
                        </div>
                    )}
                    {saved && resource && (
                        <Link
                            to={resource.destination.split("#")[0] ?? "/"}
                            hash={resource.destination.split("#")[1] ?? ""}
                            className="title-link inline-flex items-center gap-1.5"
                        >
                            {resource.area}
                            <ArrowRight size={15} aria-hidden="true" />
                        </Link>
                    )}
                    {saved && event && schedule.conditions?.flow && (
                        <InvestigationFlow pin={schedule.conditions.flow} />
                    )}
                    {blocked && (
                        <Notice tone="warning">{result.blockers.join(" ")}</Notice>
                    )}
                </>
            )}
            {testing && (
                <div className="min-w-0 space-y-3 rounded-xl border border-primary-700 p-3">
                    <div className="flex items-center gap-2 text-xs text-primary-300">
                        <Waypoints
                            size={15}
                            aria-hidden="true"
                            className="shrink-0 text-accent-300"
                        />
                        Simulation only. No run, delivery or model call.
                    </div>
                    {result && (
                        <AutomationSample
                            schedule={schedule}
                            times={times}
                            onTest={test}
                            busy={query.isFetching}
                        />
                    )}
                    {outcome && (
                        <output className="flex flex-wrap items-start gap-2 text-sm wrap-anywhere">
                            <Badge tone={outcome.matched ? "positive" : "neutral"}>
                                {outcome.matched ? "Match" : "No match"}
                            </Badge>
                            <span className="min-w-0 flex-1 basis-40">
                                {outcome.reason}{" "}
                                {event &&
                                    schedule.event === "incident_opened" &&
                                    outcome.matched &&
                                    "A matching maintenance window can delay an investigation. "}
                                {event &&
                                    schedule.conditions &&
                                    outcome.eligibleAt &&
                                    !blocked && (
                                        <>
                                            Earliest start{" "}
                                            <Timestamp value={outcome.eligibleAt} />.{" "}
                                        </>
                                    )}
                                {outcome.matched &&
                                    blocked &&
                                    "Execution is currently blocked."}
                            </span>
                        </output>
                    )}
                </div>
            )}
        </section>
    );
}
