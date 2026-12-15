import type { MiraAgent } from "@homelab/contracts/mira";
import { Badge, Button, Notice } from "@homelab/ui";
import { ChevronDown, GitFork, MessageSquarePlus } from "lucide-react";
import { type ReactNode, useState } from "react";

import { AgentPicture } from "./AgentPicture";
import type { AssignmentRow } from "./AssignmentItem";
import { Elapsed } from "./Elapsed";
import { flowLabels } from "./flowStatus";
import { FlowVisit } from "./FlowVisit";

type Trace = NonNullable<AssignmentRow["flow"]>;
function segment(flow: Trace, index: number) {
    if (flow.steps[index]?.state === "completed") return "bg-green-400/75";
    if (index !== flow.current) return "bg-transparent";
    return flow.state === "working" || flow.state === "reviewing"
        ? "bg-accent-400"
        : "bg-amber-300";
}

/** Show the current specialist and all the work or review steps behind a single assignment.
 * @param props - Recorded flow, public team directory and optional work history.
 * @returns One disclosure with a stable summary during reviews and corrections.
 */
export function FlowProgress({
    flow,
    agents,
    children,
    conversationId,
    embedded = false,
    onDiscuss,
}: {
    readonly flow: Trace;
    readonly agents: readonly MiraAgent[] | undefined;
    readonly children?: ReactNode;
    readonly conversationId?: string;
    readonly embedded?: boolean;
    readonly onDiscuss?: ((id: string) => void) | undefined;
}) {
    const [expanded, setOpen] = useState(false);
    const open = embedded || expanded;
    const active = flow.state === "working" || flow.state === "reviewing";
    const done = flow.state === "completed";
    const settledTone = done ? "positive" : "warning";
    const visit = flow.steps[flow.current];
    const profile = (id: string) => agents?.find((a) => a.id === id) ?? { id };
    const agentsSeen = new Set<string>();
    const crew = flow.steps.filter((s) => {
        if (agentsSeen.has(s.agentId)) return false;
        agentsSeen.add(s.agentId);
        return true;
    });
    return (
        <section
            className={
                embedded
                    ? "@container/flow min-w-0"
                    : "@container/flow min-w-0 overflow-clip rounded-2xl border border-white/10 bg-surface-card"
            }
        >
            {!embedded && (
                <button
                    type="button"
                    data-steps=""
                    aria-expanded={open}
                    onClick={() => setOpen(!open)}
                    className="group/flow grid w-full min-w-0 cursor-pointer grid-cols-[minmax(0,1fr)_auto] items-start gap-2 p-3 text-left hover:bg-white/4 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-safe:transition-colors"
                >
                    <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-sm font-semibold text-primary-50">
                        <span className="inline-flex min-w-0 items-start gap-2">
                            <GitFork
                                aria-hidden="true"
                                className="mt-0.5 shrink-0 rotate-90 text-accent-300"
                                size={16}
                            />
                            <span className="min-w-0 wrap-anywhere">{flow.name}</span>
                        </span>
                        <Badge tone={active ? "info" : settledTone}>
                            {flowLabels[flow.state]}
                        </Badge>
                    </span>
                    <ChevronDown
                        aria-hidden="true"
                        size={16}
                        className="mt-0.5 text-primary-400 group-aria-expanded/flow:rotate-180 motion-safe:transition-transform"
                    />
                    <span className="col-span-full flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1.5 text-xs text-primary-300">
                        <span
                            className="inline-flex shrink-0 -space-x-1.5 py-0.5"
                            aria-hidden="true"
                        >
                            {crew.slice(0, 4).map((s) => (
                                <AgentPicture
                                    key={s.agentId}
                                    agent={profile(s.agentId)}
                                    className="ring-2 ring-surface-card"
                                />
                            ))}
                        </span>
                        <span className="inline-flex max-w-full min-w-0 items-center gap-1.5">
                            {active && (
                                <span aria-hidden="true" className="agent-signal">
                                    <i />
                                    <i />
                                    <i />
                                    <i />
                                </span>
                            )}
                            {!done && visit && (
                                <span className="min-w-0 font-medium wrap-anywhere text-primary-100">
                                    {visit.agent}
                                </span>
                            )}
                            <span className="shrink-0 tabular-nums">
                                {done ? flow.steps.length : flow.current + 1} /{" "}
                                {flow.steps.length}
                                <span className="sr-only"> steps</span>
                            </span>
                        </span>
                        {flow.round > 1 && (
                            <span className="tabular-nums">Round {flow.round}</span>
                        )}
                        {active && visit?.startedAt && (
                            <span className="ms-auto">
                                <Elapsed label="Current step" since={visit.startedAt} />
                            </span>
                        )}
                    </span>
                    <span
                        aria-hidden="true"
                        className="col-span-full flex min-w-0 gap-0.5"
                    >
                        {flow.steps.map((_, i) => (
                            <span
                                key={i}
                                className="h-1 min-w-0 flex-1 rounded-full bg-white/10"
                            >
                                <span
                                    className={
                                        "block h-full rounded-full motion-safe:transition-colors " +
                                        segment(flow, i)
                                    }
                                />
                            </span>
                        ))}
                    </span>
                </button>
            )}
            {open && (
                <div
                    className={
                        embedded
                            ? "assignment-detail min-w-0 space-y-3 p-2"
                            : "assignment-detail min-w-0 space-y-3 border-t border-white/8 p-2"
                    }
                >
                    <ol
                        aria-label="Specialist steps"
                        data-compact={embedded || undefined}
                        className="flow-visits grid min-w-0"
                    >
                        {flow.steps.map((step, index) => (
                            <FlowVisit
                                key={index}
                                flow={flow}
                                index={index}
                                embedded={embedded}
                                agent={agents?.find((a) => a.id === step.agentId)}
                                conversationId={conversationId}
                            />
                        ))}
                    </ol>
                    {(flow.message || flow.findings.length > 0) && (
                        <Notice tone="warning" urgent={false}>
                            <div className="space-y-2">
                                {flow.findings.length > 0 && (
                                    <p className="font-medium">
                                        {active ? "Addressing feedback" : "Open findings"}
                                    </p>
                                )}
                                {flow.message && (
                                    <p className="text-sm leading-relaxed text-amber-100">
                                        {flow.message}
                                    </p>
                                )}
                                {flow.findings.length > 0 && (
                                    <ul className="space-y-2 text-sm leading-5 text-primary-100">
                                        {flow.findings.map((finding, index) => {
                                            const key =
                                                finding.match(/^([a-z0-9-]{1,64}): /);
                                            return (
                                                <li key={index} className="wrap-anywhere">
                                                    {key && (
                                                        <code className="me-1.5 inline rounded bg-black/30 px-1 py-0.5 text-xs text-amber-200">
                                                            {key[1]}
                                                        </code>
                                                    )}
                                                    {finding.slice(key?.[0].length ?? 0)}
                                                </li>
                                            );
                                        })}
                                    </ul>
                                )}
                                {(flow.state === "blocked" ||
                                    flow.state === "interrupted") &&
                                    onDiscuss && (
                                        <div className="flex justify-end">
                                            <Button
                                                icon={MessageSquarePlus}
                                                size="sm"
                                                variant="secondary"
                                                onClick={() => onDiscuss(flow.id)}
                                            >
                                                {flow.findings.length > 0
                                                    ? "Discuss findings"
                                                    : "Follow up"}
                                            </Button>
                                        </div>
                                    )}
                            </div>
                        </Notice>
                    )}
                    {children}
                </div>
            )}
        </section>
    );
}
