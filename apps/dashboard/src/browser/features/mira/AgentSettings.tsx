import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import {
    Button,
    ChoiceBar,
    ConfirmDialog,
    EmptyState,
    IconButton,
    Notice,
    QueryStatus,
    SearchInput,
    SectionPanel,
} from "@homelab/ui";
import { Bot, GitFork, Plus, Search, ShieldCheck } from "lucide-react";
import { useId, useRef, useState } from "react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { useOperation } from "../operations/useOperation";
import { AgentAccess } from "./AgentAccess";
import { AgentEditor } from "./AgentEditor";
import { DefaultModelsPanel } from "./DefaultModelsPanel";
import { FlowEditor } from "./FlowEditor";
import { FlowLibrary } from "./FlowLibrary";
import { modelName } from "./modelChoices";
import { SpecialistCard } from "./SpecialistCard";
import { useFlows } from "./useFlows";
import { useWorkChoices } from "./useWorkChoices";

type Editor =
    | { kind: "access"; first?: string }
    | { kind: "agent"; agent?: MiraAgent }
    | { kind: "flow"; flow?: MiraFlow | undefined; lead?: string };
type Directory = "agents" | "flows";

/** Manage specialists and their ordered flows against the same model and permission information.
 * @returns A searchable directory with one editor and separate confirmations for destructive actions.
 */
export function AgentSettings() {
    const choices = useWorkChoices();
    const { agents, models } = choices;
    const flows = useFlows();
    const [editor, edit] = useInspectorSelection<Editor>();
    const [removing, setRemoving] = useState<MiraAgent>();
    const [search, setSearch] = useState("");
    const [searching, setSearching] = useState(false);
    const searchId = useId();
    const searchBox = useRef<HTMLDivElement>(null);
    const expanded = searching || search.length > 0;
    const toggle = () => {
        if (expanded) setSearch("");
        else
            requestAnimationFrame(() =>
                searchBox.current?.querySelector("input")?.focus()
            );
        setSearching(!expanded);
    };
    const [view, setView] = useState<Directory>("agents");
    const remove = useOperation((agent: MiraAgent, signal) =>
        api.mira.agents.delete.mutate(
            { id: agent.id, version: agent.version },
            { signal }
        )
    );
    const query = search.trim().toLowerCase();
    const hint =
        "Delegated access only. Leads use the permissions of their chat or automation.";
    const directory = agents.data ?? [];
    const saved = flows.data ?? [];
    const model = (id: string | null) => (id ? modelName(models, id) : "Inherits model");
    const matches = (...values: (string | null | undefined)[]) =>
        values.some((value) => value?.toLowerCase().includes(query));
    const people = directory.filter((a) =>
        matches(a.name, a.title, a.role, a.model, model(a.model))
    );
    const matchingIds = new Set(people.map((a) => a.id));
    const plans = saved.filter(
        (flow) =>
            matches(flow.name) || flow.steps.some((step) => matchingIds.has(step.agentId))
    );
    const inUse =
        removing && flows.isSuccess
            ? saved.filter((flow) =>
                  flow.steps.some((step) => step.agentId === removing.id)
              )
            : [];
    const close = () => edit(undefined);
    const open = (agent: MiraAgent) => edit({ kind: "agent", agent });
    return (
        <>
            <DefaultModelsPanel choices={choices} />
            <div className="@container/team min-w-0 space-y-4">
                <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 [reading-flow:flex-visual]">
                    <IconButton
                        icon={Search}
                        className="order-1 aria-expanded:border-accent-400/70 aria-expanded:bg-accent-500/10 aria-expanded:text-accent-300 @min-[38rem]/team:hidden"
                        variant="secondary"
                        label={expanded ? "Close search" : "Find a specialist or flow"}
                        aria-expanded={expanded}
                        aria-controls={searchId}
                        onClick={toggle}
                    />
                    <div
                        id={searchId}
                        ref={searchBox}
                        className={
                            "order-last w-full min-w-0 @min-[38rem]/team:w-72 " +
                            (expanded ? "" : "@max-[38rem]/team:hidden")
                        }
                    >
                        <SearchInput
                            label="Search specialists and flows"
                            placeholder="Specialist, model or flow"
                            maxLength={160}
                            value={search}
                            onChange={setSearch}
                        />
                    </div>
                    <p className="hidden min-w-0 flex-1 text-sm leading-5 text-primary-400 @min-[54rem]/team:block">
                        {hint}
                    </p>
                    <div className="min-w-0 flex-1 @min-[54rem]/team:hidden @max-[25rem]/team:[&_svg]:hidden">
                        <ChoiceBar<Directory>
                            label="Team directory"
                            fullWidth
                            size="field"
                            value={view}
                            onChange={setView}
                            options={[
                                {
                                    value: "agents",
                                    label: "Specialists",
                                    icon: Bot,
                                    ...(agents.data && { count: people.length }),
                                },
                                {
                                    value: "flows",
                                    label: "Flows",
                                    icon: GitFork,
                                    ...(flows.data && { count: plans.length }),
                                },
                            ]}
                        />
                    </div>
                </div>
                <div className="grid min-w-0 grid-cols-1 items-start gap-4 @min-[54rem]/team:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
                    <div
                        className={
                            view === "agents"
                                ? "min-w-0"
                                : "hidden min-w-0 @min-[54rem]/team:block"
                        }
                    >
                        <SectionPanel
                            title="Specialists"
                            icon={Bot}
                            actions={
                                <span className="flex flex-wrap items-center justify-end gap-2">
                                    <IconButton
                                        label="Inspect agent access"
                                        icon={ShieldCheck}
                                        variant="secondary"
                                        onClick={() => edit({ kind: "access" })}
                                    />
                                    <Button
                                        aria-label="New agent"
                                        className="px-3 @max-[22rem]/team:size-11 @max-[22rem]/team:p-0"
                                        size="field"
                                        icon={Plus}
                                        onClick={() => edit({ kind: "agent" })}
                                    >
                                        <span className="@max-[22rem]/team:sr-only">
                                            New agent
                                        </span>
                                    </Button>
                                </span>
                            }
                        >
                            <QueryStatus query={agents} label="Loading agents…" />
                            {agents.isSuccess && people.length === 0 && (
                                <EmptyState
                                    icon={Bot}
                                    message={
                                        directory.length === 0
                                            ? "Mira handles work on her own. Add a specialist to share it."
                                            : "No matching specialists."
                                    }
                                />
                            )}
                            {people.length > 0 && (
                                <>
                                    <p className="text-xs leading-5 text-primary-400 @min-[54rem]/team:hidden">
                                        {hint}
                                    </p>
                                    <ul
                                        aria-label="Specialist profiles"
                                        className="grid min-w-0 grid-cols-1 gap-3 @min-[79rem]/team:grid-cols-2"
                                    >
                                        {people.map((agent) => (
                                            <SpecialistCard
                                                key={agent.id}
                                                agent={agent}
                                                model={model(agent.model)}
                                                flow={saved.find(
                                                    (flow) => flow.id === agent.flowId
                                                )}
                                                onAccess={() =>
                                                    edit({
                                                        kind: "access",
                                                        first: agent.id,
                                                    })
                                                }
                                                onEdit={() => open(agent)}
                                                onDelete={() => setRemoving(agent)}
                                                onCreateFlow={() =>
                                                    edit({ kind: "flow", lead: agent.id })
                                                }
                                            />
                                        ))}
                                    </ul>
                                </>
                            )}
                        </SectionPanel>
                    </div>
                    <div
                        className={
                            view === "flows"
                                ? "min-w-0"
                                : "hidden min-w-0 @min-[54rem]/team:block"
                        }
                    >
                        <FlowLibrary
                            query={flows}
                            agents={agents.data}
                            flows={plans}
                            onEdit={(flow) => edit({ kind: "flow", flow })}
                            onAgent={open}
                        />
                    </div>
                </div>
            </div>
            {editor?.kind === "access" && (
                <AgentAccess agents={directory} first={editor.first} onClose={close} />
            )}
            {editor?.kind === "agent" && (
                <AgentEditor
                    key={
                        editor.agent
                            ? editor.agent.id + ":" + editor.agent.version
                            : "new"
                    }
                    choices={choices}
                    agent={editor.agent}
                    onClose={close}
                />
            )}
            {editor?.kind === "flow" && (
                <FlowEditor
                    key={editor.flow ? editor.flow.id + ":" + editor.flow.version : "new"}
                    agents={directory}
                    flow={editor.flow}
                    lead={editor.lead}
                    onClose={close}
                />
            )}
            {removing && (
                <ConfirmDialog
                    title="Delete agent"
                    description={`Delete ${removing.name}? This removes the agent from all channels and deletes their reactions. Mira takes over their conversations. Messages stay.`}
                    confirmLabel="Delete agent"
                    confirmDisabled={inUse.length > 0}
                    onClose={() => setRemoving(undefined)}
                    onConfirm={async () => {
                        await remove.mutateAsync(removing);
                        setRemoving(undefined);
                    }}
                >
                    {inUse.length > 0 && (
                        <Notice tone="warning">
                            Remove {removing.name} from{" "}
                            {inUse.length === 1 ? "this flow" : "these flows"} first.
                            <ul className="mt-2 list-inside list-disc text-sm wrap-anywhere">
                                {inUse.map((flow) => (
                                    <li key={flow.id}>{flow.name}</li>
                                ))}
                            </ul>
                        </Notice>
                    )}
                </ConfirmDialog>
            )}
        </>
    );
}
