import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import { IconButton, Select, Switch, Textarea } from "@homelab/ui";
import {
    ArrowDown,
    ArrowUp,
    ChevronDown,
    ShieldCheck,
    Trash2,
    Wrench,
} from "lucide-react";
import { useState } from "react";

import { AgentLabel } from "./AgentLabel";

type Step = MiraFlow["steps"][number];

/** Edit one specialist's role and optional instructions without leaving the flow.
 * @param props - Position, current draft, directory and list editing actions.
 * @returns The Work or Review row with movement and removal controls.
 */
export function FlowStep({
    id,
    index,
    step,
    count,
    agents,
    disabled,
    onChange,
    onMove,
    onDelete,
}: {
    readonly id: number;
    readonly index: number;
    readonly step: Step;
    readonly count: number;
    readonly agents: readonly MiraAgent[];
    readonly disabled: boolean;
    readonly onChange: (step: Step) => void;
    readonly onMove: (by: 1 | -1) => void;
    readonly onDelete: () => void;
}) {
    const [open, setOpen] = useState(!!step.brief);
    const n = index + 1;
    const review = step.kind === "review";
    const person = agents.find((a) => a.id === step.agentId);
    const rights = [];
    if (!review && person?.code) rights.push("Code");
    if (!review && person?.changes) rights.push("Tasks, events and reports");
    const access = person ? rights.join(" · ") || "Read only" : "Unavailable";
    const choices = agents.map((agent) => ({
        value: agent.id,
        label: <AgentLabel agent={agent}>{agent.name}</AgentLabel>,
    }));
    return (
        <li
            tabIndex={-1}
            data-step={id}
            aria-label={"Step " + n}
            className="relative min-w-0 scroll-my-2 rounded-xl not-last:pb-5 focus-visible:outline-2 focus-visible:outline-accent-300"
        >
            {n < count && (
                <span
                    aria-hidden="true"
                    className="absolute bottom-0 left-6.75 h-5 w-px bg-primary-600"
                />
            )}
            <div className="grid min-w-0 grid-cols-1 gap-3 rounded-xl border border-white/10 bg-surface-card p-3">
                <div className="flex min-w-0 items-center justify-between gap-2">
                    <span className="flex min-w-0 items-start gap-2 text-sm font-medium text-primary-100">
                        <span
                            className={`grid size-7 shrink-0 place-items-center rounded-lg text-xs font-semibold tabular-nums ${review ? "bg-accent-400/15 text-accent-300" : "bg-white/8 text-primary-200"}`}
                        >
                            {n}
                        </span>
                        <span className="min-w-0 self-center text-xs leading-5 wrap-anywhere text-primary-300 @max-[26rem]/inspector:sr-only">
                            {access}
                        </span>
                    </span>
                    <div className="-my-1 flex items-center gap-1">
                        <IconButton
                            icon={ArrowUp}
                            className="size-9 pointer-coarse:size-11"
                            label={"Move step " + n + " up"}
                            disabled={disabled || index === 0}
                            onClick={() => onMove(-1)}
                        />
                        <IconButton
                            icon={ArrowDown}
                            className="size-9 pointer-coarse:size-11"
                            label={"Move step " + n + " down"}
                            disabled={disabled || n === count}
                            onClick={() => onMove(1)}
                        />
                        <IconButton
                            icon={Trash2}
                            variant="danger"
                            className="size-9 pointer-coarse:size-11"
                            label={"Remove step " + n}
                            disabled={disabled || count === 1}
                            onClick={onDelete}
                        />
                    </div>
                </div>
                <div className="grid min-w-0 grid-cols-1 gap-2 @min-[26rem]/inspector:grid-cols-[minmax(0,1fr)_9rem]">
                    <Select
                        label={"Specialist for step " + n}
                        disabled={disabled}
                        options={choices}
                        value={step.agentId}
                        onChange={(agentId) => onChange({ ...step, agentId })}
                    />
                    <Select
                        label={"Role for step " + n}
                        disabled={disabled}
                        value={step.kind}
                        options={[
                            {
                                value: "work",
                                label: <AgentLabel icon={Wrench}>Work</AgentLabel>,
                            },
                            {
                                value: "review",
                                label: <AgentLabel icon={ShieldCheck}>Review</AgentLabel>,
                            },
                        ]}
                        onChange={(kind) =>
                            onChange({
                                ...step,
                                kind: kind === "review" ? "review" : "work",
                                preferOther: kind === "review",
                            })
                        }
                    />
                </div>
                <span
                    aria-hidden="true"
                    className="text-xs text-primary-400 @min-[26rem]/inspector:hidden"
                >
                    {access}
                </span>
                {review && (
                    <Switch
                        label="Prefer another provider"
                        description="Use the same provider only if needed."
                        checked={step.preferOther}
                        disabled={disabled}
                        onChange={(preferOther) => onChange({ ...step, preferOther })}
                    />
                )}
                <details
                    className="group/brief min-w-0"
                    open={open}
                    onToggle={(event) => setOpen(event.currentTarget.open)}
                >
                    <summary className="inline-flex min-h-8 cursor-pointer list-none items-center gap-2 rounded text-xs font-medium text-primary-300 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300 [&::-webkit-details-marker]:hidden">
                        <ChevronDown
                            size={14}
                            aria-hidden="true"
                            className="-rotate-90 group-open/brief:rotate-0 motion-safe:transition-transform"
                        />
                        Instructions<span className="sr-only"> for step {n}</span>
                    </summary>
                    <Textarea
                        aria-label={"Step " + n + " instructions"}
                        className="mt-1"
                        rows={3}
                        maxLength={2000}
                        value={step.brief}
                        disabled={disabled}
                        onChange={(event) =>
                            onChange({ ...step, brief: event.target.value })
                        }
                    />
                </details>
            </div>
        </li>
    );
}
