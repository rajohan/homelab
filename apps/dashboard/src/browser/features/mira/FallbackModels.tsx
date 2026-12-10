import type { MiraModel } from "@homelab/contracts/mira";
import { Fieldset, Select } from "@homelab/ui";

import { keptChoice } from "./modelChoices";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

const slots = ["First fallback", "Second fallback", "Third fallback"] as const;

/**
 * Choose up to three models that work tries in order when its own model cannot run it.
 * The same picker serves Mira's settings and each conversation, automation, task and
 * agent. An empty list uses the conversation's, then the agent's, then Mira's, and the
 * picker shows the list it uses.
 * @returns One model picker per chosen fallback model and one more, up to three.
 */
export function FallbackModels({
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
     * Whose list this is: Mira's, which the others end with, an agent's, which uses
     * Mira's when empty, or a conversation's, automation's or task's.
     */
    readonly owner?: "work" | "agent" | "mira";
    /** The agent the work answers as, whose list comes before Mira's. */
    readonly agent?: string | null | undefined;
    /** The list of the conversation a task works in, which comes before the agent's. */
    readonly conversation?: readonly string[] | undefined;
    /** Mira's list as it is being edited, in place of the saved one. */
    readonly mira?: readonly string[] | undefined;
}) {
    const saved = useChatModels().data?.fallbackModels ?? [];
    const profile = useAgents().data?.find((entry) => entry.id === agent);
    // The list an empty one uses, in the order a run looks for one. Mira's own uses none.
    let inherits: { from: string; models: readonly string[] } | undefined;
    if (conversation?.length)
        inherits = { from: "conversation's list", models: conversation };
    else if (owner === "work" && profile?.fallbackModels.length)
        inherits = { from: `${profile.name}'s list`, models: profile.fallbackModels };
    else if (owner !== "mira") inherits = { from: "Mira's list", models: mira ?? saved };
    const named = (id: string) =>
        models.find((entry) => entry.model === id)?.displayName || id;
    const shown = slots.slice(0, Math.min(value.length + 1, slots.length));
    return (
        <Fieldset legend="Fallback models">
            {/* The pickers stand side by side only where each has room for a model's
                name. */}
            <div className="@container">
                <div className="grid gap-4 @lg:grid-cols-3">
                    {shown.map((slot, index) => {
                        const current = value[index] ?? "";
                        // An empty first slot shows the list the work uses instead.
                        const kept =
                            index === 0 && inherits
                                ? keptChoice(
                                      inherits.models.map(named).join(", ") || "None",
                                      inherits.from
                                  )
                                : { value: "", label: "None" };
                        const options: {
                            value: string;
                            label: string;
                            selected?: string;
                            disabled?: boolean;
                        }[] = [
                            kept,
                            ...models.map((entry) => ({
                                value: entry.model,
                                label: entry.displayName || entry.model,
                                disabled:
                                    entry.model !== current &&
                                    value.includes(entry.model),
                            })),
                        ];
                        if (current && !models.some((entry) => entry.model === current))
                            options.push({
                                value: current,
                                label: `${current} (unavailable)`,
                            });
                        // The legend names the list; each picker shows only its place in it.
                        return (
                            <div key={slot} className="flex items-center gap-2.5">
                                <span
                                    aria-hidden="true"
                                    className="w-2 text-sm text-primary-400 tabular-nums"
                                >
                                    {index + 1}
                                </span>
                                <div className="min-w-0 flex-1">
                                    <Select
                                        label={slot}
                                        value={current}
                                        disabled={!fresh || disabled}
                                        options={options}
                                        onChange={(model) => {
                                            if (!model) {
                                                onChange(
                                                    value.filter((_, at) => at !== index)
                                                );
                                                return;
                                            }
                                            const next = [...value];
                                            next[index] = model;
                                            onChange(next);
                                        }}
                                    />
                                </div>
                            </div>
                        );
                    })}
                </div>
            </div>
        </Fieldset>
    );
}
