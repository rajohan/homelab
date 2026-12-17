import type { MiraAgent } from "@homelab/contracts/mira";
import { OpenArrow } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Check, ChevronDown, CircleAlert, ShieldCheck } from "lucide-react";
import { useId, useState } from "react";

import { AgentPicture } from "./AgentPicture";
import { AssignmentDetails } from "./AssignmentDetails";
import type { AssignmentRow } from "./AssignmentItem";
import { Elapsed } from "./Elapsed";
import { flowLabels, flowTone } from "./flowStatus";

type Trace = NonNullable<AssignmentRow["flow"]>;

/** Render one recorded work or review step. Only a real work conversation
 * can expand into a request and reply.
 * @param props - Current trace, step number, available agent profile and matching attempt.
 * @returns A compact timeline row with the recorded provider and result.
 */
export function FlowVisit({
    flow,
    index,
    agent,
    conversationId,
    embedded,
}: {
    readonly flow: Trace;
    readonly index: number;
    readonly agent: MiraAgent | undefined;
    readonly conversationId: string | undefined;
    readonly embedded: boolean;
}) {
    const [open, setOpen] = useState(false);
    const id = useId();
    const step = flow.steps[index];
    if (!step) return null;
    const attempt = conversationId && step.conversationId;
    const selected = index === flow.current;
    const live = selected && (flow.state === "working" || flow.state === "reviewing");
    const stopped = selected && !live && flow.state !== "completed";
    const state = stopped ? flow.state : step.state;
    const body = (
        <>
            <AgentPicture
                agent={agent ?? { id: step.agentId }}
                size={embedded ? "sm" : "md"}
                className={
                    live
                        ? "ring-2 ring-accent-400/60 ring-offset-2 ring-offset-surface-card"
                        : ""
                }
            />
            <span className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-start gap-x-2 gap-y-1 text-xs text-primary-400 @min-[32rem]/flow:grid-cols-[minmax(0,1fr)_minmax(0,2.25fr)_minmax(0,1.25fr)] @min-[32rem]/flow:items-center">
                <span className="min-w-0 text-sm font-medium wrap-anywhere text-primary-100">
                    {!attempt && step.conversationId ? (
                        <Link
                            to="/mira/$conversationId"
                            params={{ conversationId: step.conversationId }}
                            className="arrow-link inline-block max-w-full rounded text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                        >
                            {step.agent}
                            <span className="sr-only"> · Open work chat</span>
                            <OpenArrow />
                        </Link>
                    ) : (
                        step.agent
                    )}
                </span>
                <span
                    className={
                        "inline-flex min-w-0 flex-wrap items-center justify-end gap-1 pt-0.5 text-end wrap-anywhere @max-[15rem]/flow:col-span-full @max-[15rem]/flow:justify-start @min-[32rem]/flow:col-start-3 @min-[32rem]/flow:row-start-1 @min-[32rem]/flow:pt-0 " +
                        flowTone(state)
                    }
                >
                    {state === "completed" && <Check size={14} aria-hidden="true" />}
                    {state === "blocked" && <CircleAlert size={14} aria-hidden="true" />}
                    {embedded && live && step.startedAt && (
                        <Elapsed label="Current step" since={step.startedAt} />
                    )}
                    {flowLabels[state]}
                </span>
                <span className="col-span-full flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 wrap-anywhere @min-[32rem]/flow:col-span-1 @min-[32rem]/flow:col-start-2 @min-[32rem]/flow:row-start-1">
                    {step.kind === "review" ? (
                        <span className="inline-flex items-center gap-1">
                            <ShieldCheck
                                aria-hidden="true"
                                size={13}
                                className="shrink-0"
                            />
                            Read-only review
                        </span>
                    ) : (
                        <span>Work</span>
                    )}
                    {step.provider &&
                        !step.model
                            ?.toLowerCase()
                            .startsWith(step.provider.toLowerCase()) && (
                            <span>{step.provider}</span>
                        )}
                    {step.model && <span className="min-w-0">{step.model}</span>}
                    {embedded && selected && flow.round > 1 && (
                        <span className="tabular-nums">Round {flow.round}</span>
                    )}
                </span>
            </span>
            {!embedded &&
                (attempt ? (
                    <ChevronDown
                        size={14}
                        aria-hidden="true"
                        className="mt-1.5 shrink-0 text-primary-400 group-aria-expanded/visit:rotate-180 motion-safe:transition-transform @min-[32rem]/flow:mt-0"
                    />
                ) : (
                    <span aria-hidden className="w-3.5 shrink-0" />
                ))}
        </>
    );
    return (
        <li
            aria-current={live ? "step" : undefined}
            data-stopped={stopped || undefined}
            className="flow-visit relative min-w-0"
        >
            {attempt ? (
                <button
                    type="button"
                    aria-expanded={open}
                    aria-controls={open ? id : undefined}
                    onClick={() => setOpen(!open)}
                    className="group/visit flex w-full min-w-0 cursor-pointer items-start gap-2 rounded-lg p-2 text-left hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-safe:transition-colors @min-[32rem]/flow:items-center"
                >
                    {body}
                </button>
            ) : (
                <div
                    className={
                        embedded
                            ? "flex min-w-0 items-start gap-2 p-1.5 @min-[32rem]/flow:items-center"
                            : "flex min-h-11 min-w-0 items-start gap-2 p-2 @min-[32rem]/flow:items-center"
                    }
                >
                    {body}
                </div>
            )}
            {step.preferOther && step.sameProvider && (
                <p className="ms-(--visit-indent) pb-2 text-xs text-amber-300">
                    Other provider unavailable · Same provider
                </p>
            )}
            {step.note && step.note !== flow.message && (
                <p className="ms-(--visit-indent) pb-2 text-xs leading-5 wrap-anywhere whitespace-pre-wrap text-primary-200">
                    {step.note}
                </p>
            )}
            {attempt && open && (
                <div
                    id={id}
                    className="@container/assignment mt-1 mb-2 min-w-0 rounded-xl border border-white/8 bg-surface-card @min-[20rem]/flow:ms-(--visit-indent)"
                >
                    <AssignmentDetails
                        conversationId={conversationId}
                        attempt={attempt}
                        request
                        embedded
                    />
                </div>
            )}
        </li>
    );
}
