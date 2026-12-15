import type { MiraRun } from "@homelab/contracts/mira";
import { type InfiniteScrollContinuation, MarkdownText } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Activity, Brain, CircleAlert } from "lucide-react";
import { useRef, useState } from "react";

import type { api } from "../../api/client";
import { jobActivityQuery } from "../jobs/jobActivityQuery";
import { ActivityFeed } from "./ActivityFeed";
import { MIRA } from "./agentAppearance";
import { ChatActivityDisclosure } from "./ChatActivityDisclosure";
import { describeActivity, liveAction } from "./chatActivityPresentation";
import { ChatActivityRow } from "./ChatActivityRow";
import { chatActivityRowHover } from "./chatActivityStyles";
import type { ChatDisplaySettings } from "./chatDisplay";
import { ChatSteps } from "./ChatSteps";
import type { WorkPanels, WorkSteps } from "./ChatWork";
import { Elapsed } from "./Elapsed";

const phases = {
    thinking: "Thinking…",
    replying: "Writing reply…",
    tool: "Using a tool…",
    starting: "Starting…",
    connecting: "Connecting…",
    preparing: "Preparing context…",
    compacting: "Compacting context…",
    working: "Working…",
};
/** Present current work and chronological, operator-visible tool receipts and notes.
 * @returns A single expandable timeline plus the latest run's live status or recorded outcome.
 */
export function ChatActivity({
    run,
    rows,
    display,
    total,
    working,
    continuation,
    panels,
    steps,
}: {
    readonly run: MiraRun | undefined;
    readonly panels: WorkPanels;
    readonly steps: WorkSteps;
    readonly rows: Awaited<ReturnType<typeof api.mira.activity.query>>["rows"];
    readonly display: ChatDisplaySettings;
    readonly total: number;
    readonly working: boolean;
    readonly continuation: InfiniteScrollContinuation;
}) {
    const latest = useRef<() => void>(null);
    const [behind, setBehind] = useState(false);
    const [selectedId, setSelectedId] = useState<string>();
    const selected = selectedId
        ? rows.find((row) => row.id === selectedId && row.kind === "tool")
        : undefined;
    const activity = useQuery({ ...jobActivityQuery, enabled: false });
    const workers = new Map<string, string>();
    if (display.showActivity && activity.isSuccess) {
        const { runs, restarts } = activity.data;
        for (const job of [...runs, ...restarts]) {
            if (job.finishedAt) continue;
            const key = job.receiptId ?? job.id;
            if (!workers.has(key) || job.state === "running")
                workers.set(key, job.message || job.label);
        }
    }
    function progress(row: (typeof rows)[number]) {
        return row.jobStatus === "waiting"
            ? workers.get(row.maintenanceReceipt?.jobId ?? row.id)
            : undefined;
    }
    const active = run?.state === "queued" || run?.state === "running";
    const phase = run?.activity?.phase ?? "working";
    let status = phases[phase];
    if (display.showActivity && phase === "tool" && run?.activity?.tool)
        status = liveAction(run.activity.tool);
    if (run?.state === "queued")
        status = run.message ?? `Waiting for ${run.agent ?? MIRA.name}…`;
    if (active && run.cancelRequested) status = "Stopping…";
    const liveNote =
        active && display.showActivity && phase === "thinking"
            ? run.activity?.thinking
            : undefined;
    const live =
        (active || working) && display.showActivity
            ? rows.findLast((row) => row.state === "running")
            : undefined;
    const last = live ?? rows.at(-1);
    const event = last ? describeActivity(last) : undefined;
    if (
        live &&
        !run?.cancelRequested &&
        event &&
        (!active || phase === "tool" || phase === "working")
    )
        status = event.title;
    else if (working && !active) status = "Specialist working…";
    const job = workers.size > 0 ? rows.findLast((row) => progress(row)) : undefined;
    const worker = job && progress(job);
    const unavailable = display.showActivity && !!continuation.error;
    const show = rows.length > 0 || !!liveNote || unavailable;
    const flows = display.showActivity ? (run?.flows ?? []) : [];
    const priority =
        flows.find((flow) => flow.state === "blocked" || flow.state === "interrupted") ??
        flows.find((flow) => flow.state === "working" || flow.state === "reviewing") ??
        flows.at(-1);
    const plan =
        display.showActivity && run?.activity?.plan?.length ? run.activity : undefined;
    const currentStep = plan?.plan?.find((item) => item.status === "inProgress");
    const attention =
        !!priority && (priority.state === "blocked" || priority.state === "interrupted");
    const since = active ? (run.startedAt ?? run.createdAt) : undefined;
    const hasSteps = !!(priority || plan);
    const showStatus = active || !!run?.message;
    const stepSummary = currentStep?.step ?? priority?.steps[priority.current]?.agent;
    const runNotice = !active &&
        run?.message &&
        (!hasSteps || !flows.some((flow) => flow.message === run.message)) && (
            <p className="p-3 text-sm wrap-anywhere whitespace-pre-wrap text-primary-200">
                {run.message}
            </p>
        );
    const busy = active || working;
    const tick = busy ? phase : undefined;
    const missedHistory = unavailable && continuation.hasMore;
    let brief = busy ? status : "Activity";
    if (!busy && unavailable && !missedHistory)
        brief = rows.length > 0 ? "Stale activity" : "Activity unavailable";
    const idle = !busy && run?.message;
    const actor =
        live?.agent && live.agent !== run?.agent && live.agent !== MIRA.name
            ? live.agent
            : undefined;
    const lastNote =
        busy && live && status === event?.title
            ? [actor, event.detail].filter(Boolean).join(" · ")
            : event?.summary;
    let summary = worker || liveNote || run?.message || lastNote || stepSummary;
    if (missedHistory) summary = "Earlier activity unavailable";
    else if (unavailable) summary = busy ? "Activity unavailable" : undefined;

    const stepButton = hasSteps && run && (
        <ChatSteps
            key={run.id}
            run={run}
            priority={priority}
            attention={attention}
            panels={panels}
            steps={steps}
            notice={runNotice}
        />
    );
    const activityButton = (show || (!hasSteps && showStatus)) && (
        <ChatActivityDisclosure
            label={brief}
            onLatest={behind && show ? () => latest.current?.() : undefined}
            count={
                busy || (unavailable && !missedHistory) ? undefined : total || undefined
            }
            summary={summary}
            warning={unavailable || !!idle}
            icon={idle && !hasSteps ? CircleAlert : Activity}
            open={panels.panel === "activity"}
            phase={tick}
            since={since}
            onToggle={(button) => {
                setBehind(false);
                setSelectedId(undefined);
                panels.toggle("activity", button);
            }}
        >
            {(show || runNotice) && (
                <>
                    {!hasSteps && runNotice}
                    {active && attention && (
                        <div className="flex min-w-0 items-center justify-between gap-2 px-3 py-2 text-xs text-primary-200">
                            <span className="min-w-0 wrap-anywhere">{status}</span>
                            <Elapsed since={since ?? run.createdAt} label="Run started" />
                        </div>
                    )}
                    {show && (
                        <ActivityFeed
                            latest={latest}
                            onBehind={setBehind}
                            selection={selected?.id}
                            count={rows.length}
                            continuation={continuation}
                        >
                            <ol className="@container/trail min-w-0">
                                {rows.map((row, index) => (
                                    <ChatActivityRow
                                        key={row.kind + row.id}
                                        row={row}
                                        showActor={
                                            index === 0 ||
                                            rows[index - 1]?.agent !== row.agent
                                        }
                                        agents={steps.agents}
                                        selected={selected === row}
                                        onSelect={() =>
                                            setSelectedId(
                                                selected === row ? undefined : row.id
                                            )
                                        }
                                        progress={progress(row)}
                                    />
                                ))}
                                {liveNote &&
                                    !rows.some(
                                        (row) =>
                                            row.kind === "note" &&
                                            row.message === liveNote
                                    ) && (
                                        <li
                                            className={`${chatActivityRowHover} flex gap-2 px-1 py-0.5`}
                                        >
                                            <Brain
                                                size={14}
                                                aria-hidden="true"
                                                className="mt-0.5 shrink-0 text-accent-300"
                                            />
                                            <MarkdownText>{liveNote}</MarkdownText>
                                        </li>
                                    )}
                            </ol>
                        </ActivityFeed>
                    )}
                </>
            )}
        </ChatActivityDisclosure>
    );
    return (
        <>
            {attention && stepButton}
            {activityButton}
            {!attention && stepButton}
        </>
    );
}
