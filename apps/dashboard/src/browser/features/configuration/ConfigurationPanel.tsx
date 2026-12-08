import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    EmptyState,
    ErrorNotice,
    LoadingState,
    RefreshButton,
    ScrollList,
    SectionPanel,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { FileCog } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import type { ConfigurationChange } from "./configurationChange";
import { ConfigurationDialog } from "./ConfigurationDialog";
import { ConfigurationHost } from "./ConfigurationHost";
import { configurationQuery } from "./configurationQuery";

/**
 * Review how each host's scripts, units and configuration differ from its installed release.
 * @returns Per-host statuses with a fleet check and individually confirmed changes.
 */
export function ConfigurationPanel() {
    const query = useQuery(configurationQuery);
    const hosts = query.data ?? [];
    const [selected, setSelected] = useState<ConfigurationChange>();
    const check = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    return (
        <SectionPanel
            title="Configuration"
            icon={FileCog}
            compactActions={false}
            actions={
                <RefreshButton
                    pending={check.isPending}
                    pendingLabel="Checking"
                    disabled={query.isError}
                    onClick={() =>
                        void check
                            .mutateAsync({
                                action: "configuration.inspect",
                                requestId: crypto.randomUUID(),
                            })
                            .catch(() => {})
                    }
                >
                    Check
                </RefreshButton>
            }
        >
            {query.isPending && <LoadingState label="Loading host configuration…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {check.isError && <ErrorNotice error={check.error} />}
            {query.data && hosts.length === 0 && (
                <EmptyState message="No hosts are configured for configuration checks." />
            )}
            {hosts.length > 0 && (
                <ScrollList
                    label="Host configuration"
                    rows={hosts}
                    getKey={(host) => host.source}
                    framed
                    renderItem={(host) => (
                        <ConfigurationHost
                            host={host}
                            disabled={query.isError || check.isPending}
                            onChange={setSelected}
                        />
                    )}
                />
            )}
            {selected && (
                <ConfigurationDialog
                    change={selected}
                    critical={
                        hosts.find((host) => host.source === selected.source)?.critical ??
                        false
                    }
                    onClose={() => setSelected(undefined)}
                />
            )}
        </SectionPanel>
    );
}
