import type { MiraAgent, MiraFlow } from "@homelab/contracts/mira";
import {
    Badge,
    Button,
    ConfirmDialog,
    EmptyState,
    IconButton,
    QueryStatus,
    SectionPanel,
} from "@homelab/ui";
import { GitFork, Pencil, Plus, Trash2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { FlowEditor } from "./FlowEditor";
import { FlowPath } from "./FlowPath";
import { useFlows } from "./useFlows";

/** Manage reusable flows alongside their specialists.
 * @param props.agents - Existing profiles that may work or review.
 * @returns The flow library and the selected editing surface.
 */
export function FlowLibrary({
    agents,
}: {
    readonly agents: readonly MiraAgent[] | undefined;
}) {
    const query = useFlows();
    const flows = query.data;
    const [editing, setEditing] = useState<MiraFlow | "new">();
    const [removing, setRemoving] = useState<MiraFlow>();
    const remove = useOperation((flow: MiraFlow, signal) =>
        api.mira.flows.delete.mutate({ id: flow.id, version: flow.version }, { signal })
    );
    return (
        <>
            <SectionPanel
                title="Flows"
                icon={GitFork}
                compactActions
                actions={
                    <Button
                        size="sm"
                        icon={Plus}
                        disabled={!agents?.length}
                        onClick={() => setEditing("new")}
                    >
                        New flow
                    </Button>
                }
            >
                <QueryStatus query={query} label="Loading flows…" />
                {query.isSuccess && !flows?.length && (
                    <EmptyState
                        message={
                            agents?.length === 0
                                ? "Add a specialist before creating a flow."
                                : "No saved flows. Combine work and independent reviews."
                        }
                    />
                )}
                {!!flows?.length && (
                    <ul className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,21rem),1fr))] gap-3">
                        {flows.map((flow) => {
                            const lead = agents?.find((a) => a.flowId === flow.id);
                            return (
                                <li
                                    key={flow.id}
                                    className="grid min-w-0 content-start gap-2.5 rounded-2xl border border-primary-700/80 bg-surface-card p-3 sm:p-4"
                                >
                                    <div className="flex min-w-0 items-start justify-between gap-1">
                                        <div className="flex min-w-0 flex-wrap items-center gap-2 self-center">
                                            <h4 className="text-sm font-semibold wrap-anywhere text-primary-50">
                                                {flow.name}
                                            </h4>
                                            {lead && <Badge tone="info">Default</Badge>}
                                        </div>
                                        <div className="flex shrink-0 gap-1">
                                            <IconButton
                                                label={"Edit " + flow.name + " flow"}
                                                icon={Pencil}
                                                disabled={!agents}
                                                onClick={() => setEditing(flow)}
                                            />
                                            <IconButton
                                                label={"Delete " + flow.name + " flow"}
                                                icon={Trash2}
                                                variant="danger"
                                                onClick={() => setRemoving(flow)}
                                            />
                                        </div>
                                    </div>
                                    <FlowPath steps={flow.steps} agents={agents ?? []} />
                                </li>
                            );
                        })}
                    </ul>
                )}
            </SectionPanel>
            {editing && agents && (
                <FlowEditor
                    agents={agents}
                    flow={editing === "new" ? undefined : editing}
                    onClose={() => setEditing(undefined)}
                />
            )}
            {removing && (
                <ConfirmDialog
                    title="Delete flow"
                    description={
                        "Delete " +
                        removing.name +
                        "? Completed assignments keep their history."
                    }
                    confirmLabel="Delete flow"
                    onConfirm={async () => {
                        await remove.mutateAsync(removing);
                        setRemoving(undefined);
                    }}
                    onClose={() => setRemoving(undefined)}
                />
            )}
        </>
    );
}
