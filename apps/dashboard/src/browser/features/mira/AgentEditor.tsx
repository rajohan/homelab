import type { MiraAgent } from "@homelab/contracts/mira";
import { ErrorNotice, LoadingState, Modal } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { AgentForm } from "./AgentForm";

/**
 * Write a specialist agent: what it is for, how it works and the model it runs on.
 * @returns A version-checked editor, once an existing agent's instructions are read.
 */
export function AgentEditor({
    agent,
    onClose,
}: {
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
    if (!agent) return <AgentForm onClose={onClose} />;
    if (profile.data) return <AgentForm agent={profile.data} onClose={onClose} />;
    return (
        <Modal title="Edit agent" onClose={onClose}>
            {profile.error ? (
                <ErrorNotice error={profile.error} />
            ) : (
                <LoadingState label="Loading agent…" />
            )}
        </Modal>
    );
}
