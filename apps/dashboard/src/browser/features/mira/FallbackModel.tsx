import type { MiraModel } from "@homelab/contracts/mira";
import { FormField, Select } from "@homelab/ui";

import { keptChoice } from "./modelChoices";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/**
 * Choose the model work moves to when its own model cannot run it. The same picker serves
 * Mira's settings and each conversation, automation, task and agent. Left empty, work uses
 * the conversation's, then the agent's, then Mira's, and the picker shows the one it uses.
 * @returns A labelled model picker; the list it edits holds one model or none.
 */
export function FallbackModel({
    value,
    onChange,
    models,
    fresh,
    disabled = false,
    owner = "work",
    agent,
    conversation,
    mira,
}: {
    readonly value: readonly string[];
    readonly onChange: (models: string[]) => void;
    readonly models: readonly MiraModel[];
    readonly fresh: boolean;
    readonly disabled?: boolean;
    /**
     * Whose choice this is: Mira's, which the others end with, an agent's, which uses
     * Mira's when empty, or a conversation's, automation's or task's.
     */
    readonly owner?: "work" | "agent" | "mira";
    /** The agent the work answers as, whose choice comes before Mira's. */
    readonly agent?: string | null | undefined;
    /** The choice of the conversation a task works in, which comes before the agent's. */
    readonly conversation?: readonly string[] | undefined;
    /** Mira's choice as it is being edited, in place of the saved one. */
    readonly mira?: readonly string[] | undefined;
}) {
    const saved = useChatModels().data?.fallbackModels ?? [];
    const profile = useAgents().data?.find((entry) => entry.id === agent);
    // The choice an empty one uses, in the order a run looks for one. Mira's uses none.
    let inherits: { from: string; models: readonly string[] } | undefined;
    if (conversation?.length)
        inherits = { from: "conversation's fallback", models: conversation };
    else if (owner === "work" && profile?.fallbackModels.length)
        inherits = { from: `${profile.name}'s fallback`, models: profile.fallbackModels };
    else if (owner !== "mira")
        inherits = { from: "Mira's fallback", models: mira ?? saved };
    const named = (id: string) =>
        models.find((entry) => entry.model === id)?.displayName || id;
    const current = value[0] ?? "";
    // Mira's is the default for all work, which the field says without a heading.
    const label = owner === "mira" ? "Default fallback model" : "Fallback model";
    const options: {
        value: string;
        label: string;
        selected?: string;
        disabled?: boolean;
    }[] = [
        inherits
            ? keptChoice(inherits.models.map(named).join(", ") || "None", inherits.from)
            : { value: "", label: "None" },
        ...models.map((entry) => ({
            value: entry.model,
            label: entry.displayName || entry.model,
        })),
    ];
    if (current && !models.some((entry) => entry.model === current))
        options.push({ value: current, label: `${current} (unavailable)` });
    return (
        <FormField label={label}>
            <Select
                label={label}
                value={current}
                disabled={!fresh || disabled}
                options={options}
                onChange={(model) => onChange(model ? [model] : [])}
            />
        </FormField>
    );
}
