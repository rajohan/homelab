import type { MiraAgent } from "@homelab/contracts/mira";
import { Inspector, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { AgentForm } from "./AgentForm";
import type { WorkChoices } from "./useWorkChoices";

/**
 * Write a specialist agent: what it is for, how it works and the model it runs on.
 * @returns A version-checked editor, once an existing agent's instructions are read.
 */
export function AgentEditor({
    choices,
    agent,
    onClose,
}: {
    readonly choices: WorkChoices;
    readonly agent?: MiraAgent | undefined;
    readonly onClose: () => void;
}) {
    const profile = useQuery({
        queryKey: ["operations", "mira", "agents", agent?.id, agent?.version],
        queryFn: ({ signal }) =>
            api.mira.agents.read.query({ id: agent?.id ?? "" }, { signal }),
        enabled: !!agent,
        gcTime: 0,
    });
    if (!agent) return <AgentForm choices={choices} onClose={onClose} />;
    if (profile.data)
        return <AgentForm choices={choices} agent={profile.data} onClose={onClose} />;
    return (
        <Inspector editor returnTo="agents" title="Edit agent" onClose={onClose}>
            <QueryStatus query={profile} label="Loading agent…" />
        </Inspector>
    );
}
