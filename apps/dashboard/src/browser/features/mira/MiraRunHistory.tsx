import type { TableSort } from "@homelab/contracts/tableSort";
import { EmptyState, ErrorNotice, LoadingState, SectionPanel } from "@homelab/ui";
import { Bot } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MiraRunTable } from "./MiraRunTable";
import { useAgentRuns } from "./useAgentRuns";

/**
 * Reuse agent execution history in Jobs and Mira without copying run records.
 * @returns Bounded durable run outcomes, stop controls and conversation links.
 */
export function MiraRunHistory({
    title = "Agent runs",
}: { readonly title?: string } = {}) {
    const [sort, setSort] = useState<TableSort | null>(null);
    const { query, rows, continuation } = useAgentRuns("history", sort);
    const stop = useOperation((id: string) => api.mira.runs.cancel.mutate({ id }));
    return (
        <SectionPanel tableSort icon={Bot} title={title}>
            {query.isSuccess && rows.length === 0 && !stop.error && (
                <EmptyState message="No agent runs yet." />
            )}
            {query.isPending && <LoadingState label="Loading agent runs…" />}
            {rows.length === 0 && query.error && <ErrorNotice error={query.error} />}
            {stop.error && <ErrorNotice error={stop.error} />}
            {rows.length > 0 && (
                <MiraRunTable
                    rows={rows}
                    sort={sort}
                    onSortChange={setSort}
                    onStop={(id) => stop.mutate(id)}
                    stoppingId={stop.isPending ? stop.variables : undefined}
                    continuation={continuation}
                />
            )}
        </SectionPanel>
    );
}
