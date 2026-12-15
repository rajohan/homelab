import type { MiraRun } from "@homelab/contracts/mira";
import { Select } from "@homelab/ui";
import { CircleAlert, GitFork, ListChecks } from "lucide-react";
import { type ReactNode, useId, useState } from "react";

import { ChatActivityDisclosure } from "./ChatActivityDisclosure";
import type { WorkPanels, WorkSteps } from "./ChatWork";
import { FlowProgress } from "./FlowProgress";
import { RunPlan } from "./RunPlan";

type Flow = NonNullable<MiraRun["flows"]>[number];

/** Switch between the conversation's plan and its independent specialist flows.
 * @param props - The current turn, prioritized flow and operator controls.
 * @returns One work control. Single views have no extra navigation.
 */
export function ChatSteps({
    run,
    priority,
    attention,
    panels,
    steps,
    notice,
}: {
    readonly run: MiraRun;
    readonly priority: Flow | undefined;
    readonly attention: boolean;
    readonly panels: WorkPanels;
    readonly steps: WorkSteps;
    readonly notice: ReactNode;
}) {
    const id = useId();
    const [selected, setSelected] = useState<"plan" | "flow">();
    const [chosen, setChosen] = useState<string>();
    const flows = run.flows ?? [];
    const flow = flows.find((item) => item.id === chosen) ?? priority;
    const plan = run.activity?.plan;
    const hasPlan = !!plan?.length;
    const live =
        (run.state === "queued" || run.state === "running") && !run.cancelRequested;
    const multiple = flows.length > 1;
    const mixed = hasPlan && !!flow;
    const showPlan =
        hasPlan && (!flow || (mixed && (selected ? selected === "plan" : !attention)));
    const current = plan?.find((step) => step.status === "inProgress");
    const planCount =
        plan &&
        [plan.filter((step) => step.status === "completed").length, plan.length].join(
            "/"
        );
    const flowCount =
        flow &&
        [
            flow.state === "completed" ? flow.steps.length : flow.current + 1,
            flow.steps.length,
        ].join("/");
    const flowLabel = multiple ? "Flows" : flow?.name;
    const views = [
        { name: "plan", label: "Plan", count: planCount, icon: ListChecks },
        {
            name: "flow",
            label: flowLabel,
            count: multiple ? String(flows.length) : flowCount,
            icon: GitFork,
        },
    ] as const;
    const active = showPlan ? views[0] : views[1];
    const summary = showPlan ? current?.step : flow?.steps[flow.current]?.agent;
    const icon = mixed ? ListChecks : active.icon;
    return (
        <ChatActivityDisclosure
            label={mixed ? "Steps" : (active.label ?? "Steps")}
            count={mixed ? undefined : active.count}
            summary={attention ? "Needs attention" : summary}
            warning={attention}
            icon={attention ? CircleAlert : icon}
            open={panels.panel === "steps"}
            steps
            onToggle={(button) => panels.toggle("steps", button)}
        >
            {mixed && (
                <div
                    role="tablist"
                    aria-label="Steps"
                    data-step-tabs=""
                    className="sticky top-(--work-bar) z-1 flex min-w-0 gap-1 border-b border-white/8 bg-primary-800 px-1 pt-1"
                >
                    {views.map(({ name, label, count, icon: Icon }) => (
                        <button
                            key={name}
                            type="button"
                            role="tab"
                            id={id + name}
                            aria-selected={active.name === name}
                            aria-controls={id + name + "-panel"}
                            title={label}
                            tabIndex={active.name === name ? 0 : -1}
                            onClick={() => setSelected(name)}
                            onKeyDown={(event) => {
                                if (
                                    !["ArrowLeft", "ArrowRight", "Home", "End"].includes(
                                        event.key
                                    )
                                )
                                    return;
                                event.preventDefault();
                                const start =
                                    event.key === "Home" ||
                                    (event.key !== "End" && name === "flow");
                                const next = start ? "plan" : "flow";
                                document
                                    .querySelector<HTMLButtonElement>(
                                        "#" + CSS.escape(id + next)
                                    )
                                    ?.focus({ preventScroll: true });
                                setSelected(next);
                            }}
                            className="inline-flex min-h-11 min-w-0 cursor-pointer items-center justify-center gap-1.5 border-b-2 border-transparent px-2 text-xs font-medium text-primary-300 hover:text-primary-50 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-selected:border-accent-400 aria-selected:text-accent-300 motion-safe:transition-colors pointer-fine:min-h-9"
                        >
                            <Icon size={14} aria-hidden className="shrink-0" />
                            <span className="min-w-0 truncate">{label}</span>
                            <span className="shrink-0 text-[0.6875rem] tabular-nums">
                                {count}
                            </span>
                        </button>
                    ))}
                </div>
            )}
            {notice}
            {hasPlan && (
                <div
                    id={id + "plan-panel"}
                    role={mixed ? "tabpanel" : undefined}
                    aria-labelledby={mixed ? id + "plan" : undefined}
                    hidden={!showPlan}
                    className="min-w-0"
                >
                    {showPlan && (
                        <RunPlan
                            embedded
                            steps={plan}
                            change={run.activity?.planChange}
                            since={run.activity?.stepStartedAt}
                            live={live}
                            onGuide={steps.onGuide}
                            selected={steps.selected}
                            guidance={steps.guidance}
                        />
                    )}
                </div>
            )}
            {flow && (
                <div
                    id={id + "flow-panel"}
                    role={mixed ? "tabpanel" : undefined}
                    aria-labelledby={mixed ? id + "flow" : undefined}
                    hidden={showPlan}
                    className="min-w-0"
                >
                    {!showPlan && (
                        <>
                            {multiple && (
                                <div className="p-2">
                                    <Select
                                        label="Specialist flow"
                                        value={flow.id}
                                        onChange={setChosen}
                                        options={flows.map((item, index) => ({
                                            value: item.id,
                                            label: index + 1 + ". " + item.name,
                                        }))}
                                    />
                                </div>
                            )}
                            <FlowProgress
                                flow={flow}
                                agents={steps.agents}
                                embedded
                                onDiscuss={
                                    steps.discussing === flow.id
                                        ? undefined
                                        : steps.onDiscuss
                                }
                            />
                        </>
                    )}
                </div>
            )}
        </ChatActivityDisclosure>
    );
}
