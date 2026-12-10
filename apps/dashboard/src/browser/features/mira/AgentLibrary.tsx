import type { MiraAgent } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    Card,
    ConfirmDialog,
    DropdownMenu,
    ErrorNotice,
    LoadingState,
    Modal,
    SectionHeader,
} from "@homelab/ui";
import { Pencil, Plus, Trash2, UsersRound } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentEditor } from "./AgentEditor";
import { AgentPicture } from "./AgentPicture";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/**
 * Set up the specialist agents a conversation can run as.
 * @returns The agents with their roles and models, and the controls that change them.
 */
export function AgentLibrary({ onClose }: { readonly onClose: () => void }) {
    const [editing, setEditing] = useState<MiraAgent | "new">();
    const [deleting, setDeleting] = useState<MiraAgent>();
    const agents = useAgents();
    const models = useChatModels().data?.models ?? [];
    const remove = useOperation((agent: MiraAgent) =>
        api.mira.agents.delete.mutate({ id: agent.id, version: agent.version })
    );
    return (
        <Modal title="Agents" onClose={onClose} size="wide">
            <div className="space-y-4">
                <SectionHeader
                    title="Specialist agents"
                    icon={UsersRound}
                    actions={
                        <Button icon={Plus} onClick={() => setEditing("new")}>
                            New agent
                        </Button>
                    }
                />
                <p className="text-sm text-primary-300">
                    An agent is Mira with a role: its own instructions and, if you choose,
                    its own model. Give a conversation an agent in its chat settings, or
                    write @ and the name anywhere in a message to have that agent answer
                    it. Several names get an answer from each, and @all from everyone in
                    the conversation.
                </p>
                {agents.isPending && <LoadingState label="Loading agents…" />}
                {agents.error && <ErrorNotice error={agents.error} />}
                {agents.data?.map((agent) => {
                    const model = models.find((entry) => entry.model === agent.model);
                    return (
                        <Card key={agent.id} className="space-y-2">
                            <SectionHeader
                                title={
                                    <span className="flex items-center gap-2.5">
                                        <AgentPicture agent={agent} size="md" />
                                        {agent.name}
                                    </span>
                                }
                                badge={agent.title && <Badge>{agent.title}</Badge>}
                                compactActions
                                actions={
                                    <DropdownMenu
                                        label={`Actions for ${agent.name}`}
                                        actions={[
                                            {
                                                id: "edit",
                                                label: "Edit",
                                                icon: Pencil,
                                                onSelect: () => setEditing(agent),
                                            },
                                            {
                                                id: "delete",
                                                label: "Delete",
                                                icon: Trash2,
                                                danger: true,
                                                onSelect: () => setDeleting(agent),
                                            },
                                        ]}
                                    />
                                }
                            />
                            <p className="text-sm text-primary-100">{agent.role}</p>
                            <p className="text-xs text-primary-400">
                                {agent.model
                                    ? [model?.displayName || agent.model, agent.effort]
                                          .filter(Boolean)
                                          .join(" · ")
                                    : "Uses the conversation's model"}
                            </p>
                        </Card>
                    );
                })}
                {agents.data?.length === 0 && (
                    <p className="text-sm text-primary-400">
                        No agents yet. Add one for work you want handled in a particular
                        way, such as research or code review.
                    </p>
                )}
            </div>
            {editing && (
                <AgentEditor
                    agent={editing === "new" ? undefined : editing}
                    onClose={() => setEditing(undefined)}
                />
            )}
            {deleting && (
                <ConfirmDialog
                    title="Delete agent"
                    description={`Delete ${deleting.name}. Conversations that run as this agent continue as Mira. Their messages remain.`}
                    confirmLabel="Delete agent"
                    onClose={() => setDeleting(undefined)}
                    onConfirm={async () => {
                        await remove.mutateAsync(deleting);
                        setDeleting(undefined);
                    }}
                />
            )}
        </Modal>
    );
}
