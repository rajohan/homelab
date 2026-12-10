import { FormField, Input } from "@homelab/ui";

import { AGENT_TITLES } from "./agentAppearance";

/**
 * An agent's optional title, typed or picked from common ones.
 * @returns The title field and its preset choices.
 */
export function AgentTitleField({
    value,
    disabled = false,
    onChange,
}: {
    readonly value: string;
    readonly disabled?: boolean;
    readonly onChange: (value: string) => void;
}) {
    return (
        <div>
            <FormField
                label="Title"
                description="Optional. Shown beside the name, such as Team lead."
            >
                <Input
                    value={value}
                    disabled={disabled}
                    onChange={(event) => onChange(event.target.value)}
                    maxLength={40}
                />
            </FormField>
            <fieldset aria-label="Common titles" className="mt-2 flex flex-wrap gap-1.5">
                {AGENT_TITLES.map((title) => {
                    const chosen = value.trim() === title;
                    return (
                        <button
                            key={title}
                            type="button"
                            disabled={disabled}
                            aria-pressed={chosen}
                            onClick={() => onChange(chosen ? "" : title)}
                            className={`min-h-11 rounded-full border px-3 text-xs font-medium transition-colors pointer-fine:min-h-7 ${chosen ? "border-accent-400 bg-accent-900 text-accent-100" : "border-primary-600 text-primary-300 hover:bg-primary-700 hover:text-primary-50"}`}
                        >
                            {title}
                        </button>
                    );
                })}
            </fieldset>
        </div>
    );
}
