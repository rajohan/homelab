import type { MiraModel } from "@homelab/contracts/mira";
import { Fieldset, FormField, Select } from "@homelab/ui";

const slots = ["First fallback", "Second fallback", "Third fallback"] as const;

const when =
    "Tried in order, each once, when the model cannot run the work: its account is disconnected, signed out or out of allowance, the model is no longer offered, or the provider fails before the work starts. Work that has replied, used a tool or taken your guidance does not move to another model.";

/** What an empty list uses, by whose list it is. */
const inherited = {
    work: {
        description: "Leave empty to use the agent's fallback models, or else Mira's.",
        option: "Agent's or Mira's list",
    },
    agent: {
        description: "Leave empty to use Mira's fallback models.",
        option: "Mira's list",
    },
    mira: {
        description:
            "Used by conversations, automations, tasks, reminders, agents and delegated work that have no fallback models of their own.",
        option: "None",
    },
} as const;

/**
 * Choose up to three models that work tries in order when its own model cannot run it.
 * The same picker serves Mira's settings and each conversation, automation, task and
 * agent; an empty list uses the agent's list, else the one in Mira's settings.
 * @returns One model picker per chosen fallback model and one more, up to three.
 */
export function FallbackModels({
    value,
    onChange,
    models,
    fresh,
    disabled = false,
    owner = "work",
}: {
    readonly value: readonly string[];
    readonly onChange: (models: string[]) => void;
    readonly models: readonly MiraModel[];
    readonly fresh: boolean;
    readonly disabled?: boolean;
    /**
     * Whose list this is: Mira's settings, which the others end with, an agent's, which
     * uses Mira's when empty, or a conversation's, automation's or task's.
     */
    readonly owner?: keyof typeof inherited;
}) {
    const shown = slots.slice(0, Math.min(value.length + 1, slots.length));
    return (
        <Fieldset
            legend="Fallback models"
            description={`${when} ${inherited[owner].description}`}
        >
            <div className="grid gap-4 sm:grid-cols-3">
                {shown.map((slot, index) => {
                    const current = value[index] ?? "";
                    const options: {
                        value: string;
                        label: string;
                        disabled?: boolean;
                    }[] = [
                        {
                            value: "",
                            label: index === 0 ? inherited[owner].option : "None",
                        },
                        ...models.map((entry) => ({
                            value: entry.model,
                            label: entry.displayName || entry.model,
                            disabled:
                                entry.model !== current && value.includes(entry.model),
                        })),
                    ];
                    if (current && !models.some((entry) => entry.model === current))
                        options.push({
                            value: current,
                            label: `${current} (unavailable)`,
                        });
                    return (
                        <FormField key={slot} label={slot}>
                            <Select
                                label={slot}
                                value={current}
                                disabled={!fresh || disabled}
                                options={options}
                                onChange={(model) => {
                                    if (!model) {
                                        onChange(value.filter((_, at) => at !== index));
                                        return;
                                    }
                                    const next = [...value];
                                    next[index] = model;
                                    onChange(next);
                                }}
                            />
                        </FormField>
                    );
                })}
            </div>
        </Fieldset>
    );
}
