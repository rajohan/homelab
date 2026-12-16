import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    ConfirmDialog,
    EmptyState,
    IconButton,
    Notice,
    QueryStatus,
    SectionPanel,
} from "@homelab/ui";
import { GitFork, Pencil, Plus, Trash2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { FlowSequence } from "./FlowSequence";
import type { useFlows } from "./useFlows";

/** Keep flow order and lead assignments visible next to the directory.
 * @param props - Full directory, flows matching the search and editor entry points.
 * @returns Saved definitions with read-only review steps and a versioned delete confirmation.
 */
export function FlowLibrary({
    agents,
    query,
    flows,
    onEdit,
    onAgent,
}: {
    readonly agents: readonly MiraAgent[] | undefined;
    readonly query: ReturnType<typeof useFlows>;
    readonly flows: readonly MiraFlow[];
    readonly onEdit: (flow?: MiraFlow) => void;
    readonly onAgent: (agent: MiraAgent) => void;
}) {
    const [removing, setRemoving] = useState<MiraFlow>();
    const remove = useOperation((flow: MiraFlow, signal) =>
        api.mira.flows.delete.mutate({ id: flow.id, version: flow.version }, { signal })
    );
    const owner = (id: string) => agents?.find((agent) => agent.flowId === id);
    const lead = removing && owner(removing.id);
    let empty = "No matching flows.";
    if (!query.data?.length)
        empty =
            agents?.length === 0
                ? "Add a specialist before creating a flow."
                : "No saved flows. Combine work and independent reviews.";
    return (
        <>
            <SectionPanel
                title="Flows"
                icon={GitFork}
                actions={
                    <span>
                        <Button
                            aria-label="New flow"
                            className="@max-[22rem]/team:size-11 @max-[22rem]/team:p-0"
                            size="sm"
                            icon={Plus}
                            disabled={!agents?.length}
                            onClick={() => onEdit()}
                        >
                            <span className="@max-[22rem]/team:sr-only">New flow</span>
                        </Button>
                    </span>
                }
            >
                <QueryStatus query={query} label="Loading flows…" />
                {query.isSuccess && flows.length === 0 && (
                    <EmptyState icon={GitFork} message={empty} />
                )}
                {flows.length > 0 && (
                    <ul
                        aria-label="Saved flows"
                        className="grid min-w-0 grid-cols-1 gap-3"
                    >
                        {flows.map((flow) => {
                            const pinned = owner(flow.id);
                            return (
                                <li
                                    key={flow.id}
                                    className="min-w-0 space-y-2 rounded-xl border border-white/8 bg-surface-card p-3"
                                >
                                    <div className="flex min-w-0 items-start gap-2 border-b border-white/8 pb-2">
                                        <div className="min-w-0 flex-1 space-y-1 self-center">
                                            <h3 className="text-sm font-semibold wrap-anywhere">
                                                {flow.name}
                                            </h3>
                                            {pinned && (
                                                <Badge tone="info">
                                                    Default for {pinned.name}
                                                </Badge>
                                            )}
                                        </div>
                                        <div className="flex shrink-0 gap-1">
                                            <IconButton
                                                label={`Edit ${flow.name} flow`}
                                                icon={Pencil}
                                                disabled={!agents}
                                                onClick={() => onEdit(flow)}
                                            />
                                            <IconButton
                                                label={`Delete ${flow.name} flow`}
                                                icon={Trash2}
                                                variant="danger"
                                                onClick={() => setRemoving(flow)}
                                            />
                                        </div>
                                    </div>
                                    <FlowSequence
                                        steps={flow.steps}
                                        agents={agents ?? []}
                                        onAgent={onAgent}
                                    />
                                </li>
                            );
                        })}
                    </ul>
                )}
            </SectionPanel>
            {removing && (
                <ConfirmDialog
                    title="Delete flow"
                    description={`Delete ${removing.name}? Completed assignments keep their history.`}
                    confirmLabel="Delete flow"
                    confirmDisabled={!!lead}
                    onConfirm={async () => {
                        await remove.mutateAsync(removing);
                        setRemoving(undefined);
                    }}
                    onClose={() => setRemoving(undefined)}
                >
                    {lead && (
                        <Notice tone="warning">
                            Change the default flow for {lead.name} before deleting this
                            flow.
                        </Notice>
                    )}
                </ConfirmDialog>
            )}
        </>
    );
}
