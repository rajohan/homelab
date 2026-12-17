import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import { Button, FormField, Input, Inspector, Notice } from "@homelab/ui";
import { Plus, ShieldPlus } from "lucide-react";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { EditorActions } from "./EditorActions";
import { FlowStep } from "./FlowStep";
import { useFlows } from "./useFlows";

type Step = MiraFlow["steps"][number];
type Draft = { key: number; value: Step };

function start(agents: readonly MiraAgent[]) {
    const coder = agents.find((a) => a.name === "Coder") ?? agents[0];
    const reviewer =
        agents.find((a) => a.name === "Reviewer" && a.id !== coder?.id) ??
        agents.find((a) => a.id !== coder?.id);
    const steps: Step[] = [];
    if (coder)
        steps.push({ agentId: coder.id, kind: "work", brief: "", preferOther: false });
    if (reviewer)
        steps.push({
            agentId: reviewer.id,
            kind: "review",
            brief: "",
            preferOther: true,
        });
    return steps;
}

function problem(steps: readonly Step[], agents: readonly MiraAgent[], pinned: boolean) {
    if (steps[0]?.kind !== "work") return "Start with a work step.";
    if (pinned)
        return "Remove the default on the original agent before changing the first step.";
    if (steps.length < 2) return "Add another specialist or a review.";
    let writer = "";
    for (const [i, step] of steps.entries()) {
        if (!agents.some((a) => a.id === step.agentId))
            return "Select a specialist for step " + (i + 1) + ".";
        if (step.kind === "work") writer = step.agentId;
        else if (step.agentId === writer)
            return "Choose a different reviewer for step " + (i + 1) + ".";
    }
    if (steps.some((s) => s.kind === "review") && steps.at(-1)?.kind !== "review")
        return "End with a review so the last changes are checked.";
    return;
}

/** Combine delegated work and read-only reviews in an ordered flow.
 * @param props - Frozen definition at open, specialist directory and dismissal.
 * @returns A version-checked editor with keyboard-accessible reordering.
 */
export function FlowEditor({
    flow,
    agents,
    onClose,
}: {
    readonly flow: MiraFlow | undefined;
    readonly agents: readonly MiraAgent[];
    readonly onClose: () => void;
}) {
    const [name, setName] = useState(flow?.name ?? "");
    const [rows, setRows] = useState<Draft[]>(() =>
        (flow?.steps ?? start(agents)).map((value, key) => ({ value, key }))
    );
    const next = useRef(rows.length);
    const list = useRef<HTMLOListElement>(null);
    const live = useFlows();
    const stale =
        flow &&
        live.isSuccess &&
        live.data.find((item) => item.id === flow.id)?.version !== flow.version;
    const steps = rows.map((row) => row.value);
    const pinned =
        !!flow &&
        agents.some(
            (agent) => agent.flowId === flow.id && agent.id !== steps[0]?.agentId
        );
    const warning = stale
        ? "This flow changed. Reopen it to use the current version."
        : problem(steps, agents, pinned);
    const save = useOperation((_: void, signal) => {
        const [first, second, ...rest] = steps;
        if (!first || !second) throw new Error("A flow needs at least two steps.");
        return api.mira.flows.save.mutate(
            {
                ...(flow ? { id: flow.id, version: flow.version } : {}),
                name: name.trim(),
                steps: [first, second, ...rest],
            },
            { signal }
        );
    });
    const pending = save.isPending;
    const invalid = !!warning || !name.trim();
    function focus(key: number | undefined) {
        requestAnimationFrame(() => {
            const row = list.current?.querySelector<HTMLElement>(
                '[data-step="' + key + '"]'
            );
            row?.focus({ preventScroll: true });
            row?.scrollIntoView({ block: "nearest" });
        });
    }
    function append(kind: Step["kind"]) {
        const key = next.current++;
        const author = steps.findLast((step) => step.kind === "work")?.agentId;
        const choices = agents.filter((a) => a.id !== author);
        const suggested = kind === "review" ? ["Reviewer", "QA"] : ["Coder"];
        const agent =
            suggested
                .map((name) =>
                    choices.find(
                        (a) => a.name === name && !steps.some((s) => s.agentId === a.id)
                    )
                )
                .find(Boolean) ??
            choices[0] ??
            agents[0];
        setRows([
            ...rows,
            {
                key,
                value: {
                    agentId: agent?.id ?? "",
                    kind,
                    brief: "",
                    preferOther: kind === "review",
                },
            },
        ]);
        focus(key);
    }
    return (
        <Inspector
            editor
            returnTo="flows"
            title={flow ? "Edit flow" : "New flow"}
            onClose={onClose}
            dismissible={!pending}
        >
            <form
                className="grid min-w-0 grid-cols-1 gap-4"
                onSubmit={(event) => {
                    event.preventDefault();
                    if (!pending && !invalid)
                        void save
                            .mutateAsync(undefined)
                            .then(onClose)
                            .catch(() => {});
                }}
            >
                <FormField label="Name">
                    <Input
                        value={name}
                        maxLength={64}
                        required
                        disabled={pending}
                        placeholder="e.g. Build and verify"
                        onChange={(event) => setName(event.target.value)}
                    />
                </FormField>
                <ol
                    ref={list}
                    aria-label="Flow steps"
                    className="grid min-w-0 grid-cols-1"
                >
                    {rows.map(({ value, key }, i) => (
                        <FlowStep
                            key={key}
                            index={i}
                            id={key}
                            step={value}
                            count={rows.length}
                            agents={agents}
                            disabled={pending}
                            onChange={(updated) =>
                                setRows(rows.with(i, { value: updated, key }))
                            }
                            onMove={(shift) => {
                                const order = [...rows];
                                order.splice(i, 1);
                                order.splice(i + shift, 0, { value, key });
                                setRows(order);
                                focus(key);
                            }}
                            onDelete={() => {
                                setRows(rows.filter((item) => item.key !== key));
                                focus((rows[i + 1] ?? rows[i - 1])?.key);
                            }}
                        />
                    ))}
                </ol>
                <div className="flex flex-wrap gap-2">
                    <Button
                        size="sm"
                        className="grow"
                        icon={Plus}
                        variant="secondary"
                        disabled={pending || rows.length >= 24}
                        onClick={() => append("work")}
                    >
                        Add work
                    </Button>
                    <Button
                        size="sm"
                        className="grow"
                        icon={ShieldPlus}
                        variant="secondary"
                        disabled={pending || rows.length >= 24 || agents.length < 2}
                        onClick={() => append("review")}
                    >
                        Add review
                    </Button>
                </div>
                {warning && (
                    <Notice tone="warning" urgent={false}>
                        {warning}
                    </Notice>
                )}
                <EditorActions
                    label="Save flow"
                    pending={pending}
                    disabled={invalid}
                    error={save.error}
                    onClose={onClose}
                />
            </form>
        </Inspector>
    );
}
