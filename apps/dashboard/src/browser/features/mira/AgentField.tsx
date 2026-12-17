import type { MiraChatSettings } from "@homelab/contracts/mira";
import { FormField, Select } from "@homelab/ui";
import type { ReactNode } from "react";

import { MIRA } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import type { WorkChoices } from "./useWorkChoices";

/** Choose the lead for this work without changing their profile or granting access.
 * @returns A scoped picker only when the operator has a specialist to choose.
 */
export function AgentField({
    choices: { agents },
    settings,
    onChange,
    disabled,
    scope,
}: {
    readonly choices: WorkChoices;
    readonly settings: MiraChatSettings;
    readonly onChange: (value: MiraChatSettings) => void;
    readonly disabled: boolean;
    readonly scope: "Conversation" | "Task" | "Automation";
}) {
    const options: { value: string; label: ReactNode; selected?: ReactNode }[] = [
        { value: "", label: <AgentLabel agent="mira">{MIRA.name}</AgentLabel> },
        ...(agents.data ?? []).map((agent) => ({
            value: agent.id,
            selected: <AgentLabel agent={agent}>{agent.name}</AgentLabel>,
            label: (
                <AgentLabel agent={agent}>
                    {agent.name} · {agent.role}
                </AgentLabel>
            ),
        })),
    ];
    if (settings.agent && !agents.data?.some((a) => a.id === settings.agent))
        options.push({
            value: settings.agent,
            label: agents.isPending ? "Loading…" : "Agent unavailable",
        });
    if (options.length === 1) return null;
    return (
        <FormField label="Agent">
            <Select
                label={`${scope} agent`}
                value={settings.agent ?? ""}
                disabled={disabled}
                options={options}
                onChange={(agent) => {
                    const { agent: _, ...rest } = settings;
                    onChange(agent ? { ...rest, agent } : rest);
                }}
            />
            {settings.agent && (
                <p className="text-xs text-primary-400">
                    {scope === "Automation"
                        ? "This agent uses the automation’s permissions."
                        : "This agent leads the work with the same access as Mira. Delegation limits apply only to subtasks."}
                </p>
            )}
        </FormField>
    );
}
