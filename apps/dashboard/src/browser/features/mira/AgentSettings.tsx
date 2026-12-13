import type { MiraAgent } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    ConfirmDialog,
    ErrorNotice,
    IconButton,
    LoadingState,
    SectionPanel,
} from "@homelab/ui";
import {
    Bot,
    Check,
    CircleX,
    Pencil,
    Plus,
    SlidersHorizontal,
    Trash2,
} from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentEditor } from "./AgentEditor";
import { AgentPicture } from "./AgentPicture";
import { type MiraDefaultChoice, MiraDefaults } from "./MiraDefaults";
import { thinkingName } from "./modelChoices";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/** Manage shared defaults and specialist profiles in one place.
 * @returns The shared model choices and editable profiles with their delegation limits.
 */
export function AgentSettings() {
    const agents = useAgents();
    const models = useChatModels();
    const catalog = models.data;
    const fresh = models.isSuccess && models.data.fresh;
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
                {models.error && <ErrorNotice error={models.error} />}
                {models.isPending ? (
                    <LoadingState label="Loading models…" />
                ) : (
                    catalog && (
                        <>
                            <MiraDefaults
                                value={chosen}
                                onChange={setDraft}
                                models={catalog?.models ?? []}
                                fresh={fresh}
                                disabled={save.isPending}
                            />
                            {catalog?.defaultModel &&
                                catalog.defaultModel !==
                                    (chosen.model ??
                                        catalog.models.find((entry) => entry.isDefault)
                                            ?.model) &&
                                !draft && (
                                    <p className="text-sm wrap-anywhere text-primary-300">
                                        Active model ·{" "}
                                        {displayModel(catalog.defaultModel)}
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
                    )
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
                {agents.error && <ErrorNotice error={agents.error} />}
                {agents.isPending && <LoadingState label="Loading agents…" />}
                {!agents.data?.length && agents.isSuccess && (
                    <p className="text-sm text-primary-300">
                        Mira handles work on her own. Add a specialist to share it.
                    </p>
                )}
                {!!agents.data?.length && (
                    <>
                        <p className="text-sm text-primary-300">
                            Delegation limits apply to subtasks. A lead agent uses the
                            permissions of the chat or automation.
                        </p>
                        <ul className="@container/profiles divide-y divide-primary-700">
                            {agents.data.map((agent) => (
                                <li
                                    key={agent.id}
                                    className="grid grid-cols-[auto_minmax(0,1fr)_auto] items-center gap-x-2 gap-y-1 py-3 last:pb-0 @min-[32rem]/profiles:grid-cols-[auto_minmax(9rem,2fr)_minmax(0,3fr)_auto]"
                                >
                                    <AgentPicture agent={agent} size="md" />
                                    <div className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1">
                                        <span className="min-w-0 text-sm font-medium wrap-anywhere text-primary-100">
                                            {agent.name}
                                        </span>
                                        {agent.title && <Badge>{agent.title}</Badge>}
                                    </div>
                                    <div className="col-span-3 row-start-2 min-w-0 text-sm wrap-anywhere @min-[32rem]/profiles:col-span-1 @min-[32rem]/profiles:col-start-3 @min-[32rem]/profiles:row-start-1">
                                        <p className="text-primary-300">{agent.role}</p>
                                        <p className="text-xs text-primary-400">
                                            {[
                                                displayModel(agent.model),
                                                agent.effort &&
                                                    thinkingName(agent.effort),
                                                agent.changes &&
                                                    "Task, calendar and report edits",
                                                agent.code && "Code edits",
                                                !agent.changes &&
                                                    !agent.code &&
                                                    "Read-only subtasks",
                                            ]
                                                .filter(Boolean)
                                                .join(" · ")}
                                        </p>
                                    </div>
                                    <div className="col-start-3 row-start-1 flex shrink-0 @min-[32rem]/profiles:col-start-4">
                                        <IconButton
                                            label={`Edit ${agent.name}`}
                                            icon={Pencil}
                                            onClick={() => setEditing(agent)}
                                        />
                                        <IconButton
                                            variant="danger"
                                            label={`Delete ${agent.name}`}
                                            icon={Trash2}
                                            onClick={() => setRemoving(agent)}
                                        />
                                    </div>
                                </li>
                            ))}
                        </ul>
                    </>
                )}
            </SectionPanel>
            {editing && (
                <AgentEditor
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
