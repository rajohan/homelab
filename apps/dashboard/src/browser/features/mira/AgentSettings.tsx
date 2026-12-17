import type { MiraAgent } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    ConfirmDialog,
    EmptyState,
    ErrorNotice,
    QueryStatus,
    SectionPanel,
} from "@homelab/ui";
import { Bot, Check, CircleX, Plus, SlidersHorizontal } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentEditor } from "./AgentEditor";
import { FlowLibrary } from "./FlowLibrary";
import { type MiraDefaultChoice, MiraDefaults } from "./MiraDefaults";
import { SpecialistCard } from "./SpecialistCard";
import { useWorkChoices } from "./useWorkChoices";

/** Manage shared defaults and specialist profiles in one place.
 * @returns The shared model choices and editable profiles with their delegation limits.
 */
export function AgentSettings() {
    const choices = useWorkChoices();
    const { agents, catalog: models, fresh } = choices;
    const catalog = models.data;
    const [editing, setEditing] = useState<MiraAgent | "new">();
    const [removing, setRemoving] = useState<MiraAgent>();
    const [draft, setDraft] = useState<MiraDefaultChoice>();
    const chosen = draft ?? {
        model: catalog?.chosenModel ?? null,
        effort: catalog?.chosenEffort ?? null,
        fallbackModels: catalog?.fallbackModels ?? [],
    };
    const save = useOperation(
        async (choice: MiraDefaultChoice, signal) => {
            await api.mira.defaultModel.mutate(
                { ...choice, fallbackModels: [...choice.fallbackModels] },
                { signal }
            );
            await models.refetch();
        },
        () => setDraft(undefined)
    );
    const remove = useOperation((agent: MiraAgent, signal) =>
        api.mira.agents.delete.mutate(
            { id: agent.id, version: agent.version },
            { signal }
        )
    );
    const displayModel = (id?: string | null) =>
        catalog?.models.find((item) => item.model === id)?.displayName ||
        id ||
        "Default model";
    return (
        <>
            <SectionPanel
                title="Model defaults"
                icon={SlidersHorizontal}
                badge={
                    models.isSuccess &&
                    !fresh && (
                        <output>
                            <Badge tone="warning">Mira offline</Badge>
                        </output>
                    )
                }
            >
                <QueryStatus query={models} label="Loading models…" />
                {catalog && (
                    <>
                        <MiraDefaults
                            value={chosen}
                            onChange={setDraft}
                            choices={choices}
                            disabled={save.isPending}
                        />
                        {catalog.defaultModel &&
                            catalog.defaultModel !==
                                (chosen.model ??
                                    catalog.models.find((entry) => entry.isDefault)
                                        ?.model) &&
                            !draft && (
                                <p className="text-sm wrap-anywhere text-primary-300">
                                    Active model · {displayModel(catalog.defaultModel)}
                                </p>
                            )}
                        {save.error && <ErrorNotice error={save.error} />}
                        {draft && (
                            <div className="flex flex-wrap justify-end gap-2">
                                <Button
                                    icon={CircleX}
                                    variant="secondary"
                                    disabled={save.isPending}
                                    onClick={() => {
                                        setDraft(undefined);
                                        save.reset();
                                    }}
                                >
                                    Cancel
                                </Button>
                                <Button
                                    icon={Check}
                                    busy={save.isPending}
                                    disabled={!fresh}
                                    onClick={() => save.mutate(draft)}
                                >
                                    Save defaults
                                </Button>
                            </div>
                        )}
                    </>
                )}
            </SectionPanel>
            <SectionPanel
                title="Specialists"
                icon={Bot}
                compactActions
                actions={
                    <Button size="sm" icon={Plus} onClick={() => setEditing("new")}>
                        New agent
                    </Button>
                }
            >
                <QueryStatus query={agents} label="Loading agents…" />
                {!agents.data?.length && agents.isSuccess && (
                    <EmptyState message="Mira handles work on her own. Add a specialist to share it." />
                )}
                {!!agents.data?.length && (
                    <>
                        <p className="text-sm text-primary-300">
                            These limits apply to delegated work. Lead agents use the
                            permissions of their chat or automation.
                        </p>
                        <ul
                            aria-label="Specialist profiles"
                            className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,18rem),1fr))] gap-3"
                        >
                            {agents.data.map((agent) => (
                                <SpecialistCard
                                    key={agent.id}
                                    agent={agent}
                                    model={
                                        agent.model
                                            ? displayModel(agent.model)
                                            : "Inherits model"
                                    }
                                    onEdit={() => setEditing(agent)}
                                    onDelete={() => setRemoving(agent)}
                                />
                            ))}
                        </ul>
                    </>
                )}
            </SectionPanel>
            <FlowLibrary agents={agents.data} />
            {editing && (
                <AgentEditor
                    choices={choices}
                    agent={editing === "new" ? undefined : editing}
                    onClose={() => setEditing(undefined)}
                />
            )}
            {removing && (
                <ConfirmDialog
                    title="Delete agent"
                    description={`Delete ${removing.name}? This removes the agent from all channels and deletes their reactions. Mira takes over their conversations. Messages stay.`}
                    confirmLabel="Delete agent"
                    onClose={() => setRemoving(undefined)}
                    onConfirm={async () => {
                        await remove.mutateAsync(removing);
                        setRemoving(undefined);
                    }}
                />
            )}
        </>
    );
}
