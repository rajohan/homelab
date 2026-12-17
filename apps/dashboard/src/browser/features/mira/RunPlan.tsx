import type { MiraMessage, MiraRun, MiraStepTarget } from "@homelab/contracts/mira";
import { formatDateTime, useMediaQuery } from "@homelab/ui";
import {
    Check,
    ChevronDown,
    Circle,
    CircleDashed,
    CornerDownRight,
    History,
    ListChecks,
    MessageSquarePlus,
    Minus,
} from "lucide-react";
import { useId, useState } from "react";

import { Elapsed } from "./Elapsed";
import { GuidanceReceipt } from "./GuidanceReceipt";

type Step = NonNullable<NonNullable<MiraRun["activity"]>["plan"]>[number];

const marks = {
    completed: [Check, "Completed", "done"],
    inProgress: [Circle, "In progress", "current"],
    pending: [CircleDashed, "Pending", "waiting"],
    stopped: [Minus, "Incomplete", "waiting"],
} as const;

/** Show an agent's last public plan without inferring progress from tool calls or run outcome.
 * @param props.steps - Ordered snapshot from this specific run.
 * @param props.change - Last change to step titles or order.
 * @param props.since - When the provider first reported the current step in progress.
 * @param props.live - Whether this run is still working and can update its plan.
 * @param props.onGuide - Offer reference selection only when this specific run can take a note.
 * @param props.selected - The reference in the operator's draft, if any.
 * @param props.guidance - The most recent operator update associated with this run.
 * @returns A collapsible checklist, absent until a plan has actually been shared.
 */
export function RunPlan({
    steps,
    embedded = false,
    change,
    since,
    live,
    guidance,
    onGuide,
    selected,
}: {
    readonly onGuide?: ((step: MiraStepTarget["step"]) => void) | undefined;
    readonly selected?: MiraStepTarget["step"] | undefined;
    readonly embedded?: boolean;
    readonly steps?: readonly Step[] | undefined;
    readonly change?: NonNullable<MiraRun["activity"]>["planChange"];
    readonly since?: string | null | undefined;
    readonly live: boolean;
    readonly guidance?: MiraMessage | undefined;
}) {
    const [expanded, setExpanded] = useState<boolean>();
    const id = useId();
    const compact = useMediaQuery("(max-height: 32rem), (max-width: 21rem)");
    if (!steps?.length) return null;
    const current = steps.find(({ status }) => status === "inProgress");
    const done = steps.filter(({ status }) => status === "completed").length;
    const open =
        embedded ||
        (expanded ??
            (live &&
                !compact &&
                steps.length <= 6 &&
                steps.every(({ step }) => step.length <= 110)));
    const reference = guidance?.delivery?.step;
    const shifted = reference && steps[reference.number - 1]?.step !== reference.label;
    const title = !live && done < steps.length ? "Last plan" : "Plan";
    return (
        <section
            aria-label="Agent plan"
            className={
                embedded
                    ? "run-plan min-w-0 pt-2"
                    : "run-plan min-w-0 overflow-clip rounded-2xl border border-white/10 bg-surface-card"
            }
        >
            {!embedded && (
                <button
                    type="button"
                    aria-expanded={open}
                    aria-controls={id}
                    data-steps=""
                    onClick={() => setExpanded(!open)}
                    className="group/plan flex min-h-10 w-full min-w-0 cursor-pointer items-center gap-2 px-3 py-1.5 text-left text-sm font-medium transition-colors hover:brightness-115 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none pointer-coarse:min-h-11"
                >
                    <ListChecks
                        size={17}
                        className="shrink-0 text-accent-300"
                        aria-hidden="true"
                    />
                    <span className="shrink-0">{title}</span>
                    <span className="shrink-0 text-xs text-primary-400 tabular-nums">
                        {done}/{steps.length}
                        <span className="sr-only"> steps completed</span>
                    </span>
                    <span
                        className="line-clamp-2 min-w-0 flex-1 text-xs wrap-anywhere text-primary-300"
                        title={!open && live ? current?.step : undefined}
                    >
                        {!open && live && current?.step}
                    </span>
                    {open && live && current && since && (
                        <Elapsed since={since} label="Current step started" />
                    )}
                    <ChevronDown
                        size={15}
                        aria-hidden="true"
                        className="shrink-0 text-primary-400 group-aria-expanded/plan:rotate-180 motion-safe:transition-transform"
                    />
                </button>
            )}
            <div id={id} hidden={!open}>
                {open && (
                    <ol
                        className={
                            embedded
                                ? "run-steps px-2 pb-2 text-sm"
                                : "run-steps p-2 text-sm"
                        }
                    >
                        {steps.map(({ step, status }, index) => {
                            const [Icon, label, stage] =
                                marks[
                                    !live && status !== "completed" ? "stopped" : status
                                ];
                            const completed = status === "completed";
                            const interactive = live && !completed && onGuide;
                            const chosen =
                                selected?.number === index + 1 && selected.label === step;
                            return (
                                <li
                                    key={index + ":" + step}
                                    data-stage={stage}
                                    aria-current={
                                        stage === "current" ? "step" : undefined
                                    }
                                    data-guide={interactive ? "" : undefined}
                                    data-chosen={chosen || undefined}
                                    className="group/step relative flex scroll-mt-14 items-start gap-2.5 rounded-lg px-1.5 py-1 text-primary-400 data-chosen:ring-1 data-chosen:ring-accent-400/60 data-chosen:ring-inset data-guide:pr-10 data-guide:hover:bg-white/5 data-[stage=current]:font-medium data-[stage=current]:text-primary-50 data-[stage=done]:text-primary-200"
                                >
                                    <span className="step-mark mt-0.5 grid size-4 shrink-0 place-items-center rounded-full">
                                        <Icon
                                            size={completed ? 11 : 14}
                                            aria-hidden="true"
                                            strokeWidth={completed ? 3 : 2}
                                        />
                                    </span>
                                    <span className="min-w-0 leading-5 text-pretty wrap-anywhere">
                                        <span className="sr-only">{label}. </span>
                                        {step}
                                        {change && !change.previous.includes(step) && (
                                            <span className="ml-2 inline-block text-xs font-medium text-accent-300">
                                                New
                                            </span>
                                        )}
                                    </span>
                                    {interactive && (
                                        <button
                                            type="button"
                                            title={`Guide step ${index + 1}`}
                                            aria-label={`Guide step ${index + 1} · ${step}`}
                                            onClick={() =>
                                                onGuide({
                                                    number: index + 1,
                                                    label: step,
                                                })
                                            }
                                            className="absolute inset-0 flex cursor-pointer items-start justify-end rounded-lg pt-1.5 pr-2 text-primary-400 transition-colors hover:text-accent-200 focus-visible:text-accent-200 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                                        >
                                            <MessageSquarePlus
                                                size={15}
                                                aria-hidden="true"
                                                className="group-data-chosen/step:text-accent-300"
                                            />
                                        </button>
                                    )}
                                </li>
                            );
                        })}
                    </ol>
                )}
            </div>
            {open && change && (
                <details className="group/revision mx-2 mb-2 rounded-lg bg-black/30 text-xs text-primary-300">
                    <summary className="flex min-h-9 cursor-pointer list-none flex-wrap items-center gap-x-2 gap-y-1 rounded-lg px-2.5 py-1.5 hover:text-white focus-visible:outline-2 focus-visible:outline-accent-300 pointer-coarse:min-h-11 [&::-webkit-details-marker]:hidden">
                        <History aria-hidden="true" size={14} />
                        Plan changed
                        <time
                            className="ml-auto text-primary-400 tabular-nums"
                            dateTime={change.changedAt}
                            title={formatDateTime(change.changedAt)}
                        >
                            {new Date(change.changedAt).toLocaleTimeString("en-GB", {
                                hour: "2-digit",
                                minute: "2-digit",
                            })}
                        </time>
                        <ChevronDown
                            size={14}
                            aria-hidden="true"
                            className="group-open/revision:rotate-180 motion-safe:transition-transform"
                        />
                    </summary>
                    <div className="border-t border-white/8 px-3 py-2">
                        <p className="mb-1 font-medium text-primary-100">Previous plan</p>
                        <ol className="ml-4 list-decimal space-y-1.5 wrap-anywhere">
                            {change.previous.map((title, i) => (
                                <li
                                    key={i + title}
                                    className={
                                        steps.some((s) => s.step === title)
                                            ? ""
                                            : "text-amber-300 line-through"
                                    }
                                >
                                    {title}
                                </li>
                            ))}
                        </ol>
                    </div>
                </details>
            )}
            {open && guidance?.delivery && (
                <div className="m-2 mt-0 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 rounded-lg bg-black/40 px-2.5 py-2 text-xs text-primary-200">
                    {shifted && (
                        <span className="w-full text-pretty wrap-anywhere text-accent-300">
                            Earlier step {reference.number} · {reference.label}
                        </span>
                    )}
                    <span className="flex min-w-0 flex-[1_1_9rem] items-center gap-2">
                        <CornerDownRight
                            size={14}
                            className="shrink-0 text-primary-400"
                            aria-hidden="true"
                        />
                        <span className="truncate" title={guidance.content}>
                            <span className="sr-only">Latest guidance. </span>
                            {reference && !shifted && (
                                <strong className="mr-2 font-medium text-accent-300">
                                    Step {reference.number}
                                </strong>
                            )}
                            {guidance.content || "Attachment"}
                        </span>
                    </span>
                    <GuidanceReceipt message={guidance} />
                </div>
            )}
        </section>
    );
}
