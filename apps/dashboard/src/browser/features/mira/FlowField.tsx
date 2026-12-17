import type { MiraAgent } from "@homelab/contracts/mira";
import { FormField, QueryStatus, Select } from "@homelab/ui";

import { FlowPath } from "./FlowPath";
import { useFlows } from "./useFlows";

/** Select a specialist's default or the override for a single chat.
 * @param props - The selection, lead identity and allowed editing scope.
 * @returns A scoped selection and the ordered steps it will run.
 */
export function FlowField({
    agents = [],
    profile = false,
    agent,
    value,
    disabled,
    onChange,
}: {
    readonly agents: readonly MiraAgent[] | undefined;
    readonly profile?: boolean;
    readonly agent: string | null | undefined;
    readonly value: string | null | undefined;
    readonly disabled: boolean;
    readonly onChange: (value: string) => void;
}) {
    const query = useFlows();
    const { data, isPending } = query;
    const defaults = agents.find((a) => a.id === agent)?.flowId;
    const available = (data ?? []).filter(
        (flow) => !profile || flow.steps[0]?.agentId === agent
    );
    const choices = [
        { value: "", label: profile ? "No default flow" : "Follow agent default" },
        ...(profile ? [] : [{ value: "off", label: "No automatic flow" }]),
        ...available.map((flow) => ({ value: flow.id, label: flow.name })),
    ];
    if (value && !choices.some((c) => c.value === value))
        choices.push({ value, label: isPending ? "Loading…" : "Flow unavailable" });
    const chosen = available.find(
        (flow) => flow.id === (value || (!profile && defaults))
    );
    return (
        <>
            <FormField label={profile ? "Default flow" : "Conversation flow"}>
                <Select
                    label={profile ? "Default flow" : "Conversation flow"}
                    value={value ?? ""}
                    disabled={disabled || isPending}
                    options={choices}
                    onChange={onChange}
                />
                {chosen && (
                    <div className="space-y-1.5 pt-1">
                        {!value && (
                            <p className="text-xs wrap-anywhere text-primary-300">
                                {chosen.name}
                            </p>
                        )}
                        <FlowPath steps={chosen.steps} agents={agents} />
                    </div>
                )}

                {profile && available.length === 0 && query.isSuccess && (
                    <p className="text-xs text-primary-400">
                        Create a flow that starts with this agent in Settings.
                    </p>
                )}
            </FormField>
            <QueryStatus query={query} label="Loading flows…" source="Flows" />
        </>
    );
}
