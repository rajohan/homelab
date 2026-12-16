import type { MiraSwitch } from "@homelab/contracts/mira";
import {
    Badge,
    CatalogRow,
    EmptyState,
    ErrorNotice,
    Notice,
    OpenArrow,
    QueryStatus,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { GitPullRequest, type LucideIcon, Plug, Terminal } from "lucide-react";

import { api } from "../../api/client";
import { InventoryToolbar } from "../operations/InventoryToolbar";
import { MiraControlButton } from "./MiraControlButton";
import { pauseDetails, useEnableControl } from "./useEnableControl";

const integrationIcons: Partial<Record<string, LucideIcon>> = {
    "integration:github": GitPullRequest,
    "code:main": Terminal,
};

/**
 * Show provisioned integration availability and independent human-controlled pauses.
 * @param props - Current account switches read by the Automations page.
 * @returns Shared integration cards with clear configuration, connection and recovery states.
 */
export function MiraIntegrations({
    controls,
}: {
    readonly controls: readonly MiraSwitch[] | undefined;
}) {
    const status = useQuery({
        queryKey: ["operations", "mira", "integrations"],
        queryFn: ({ signal }) => api.mira.integrations.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const enable = useEnableControl();
    const integrations = status.data?.filter(
        (item) => item.key !== "integration:agentmail"
    );
    return (
        <>
            <InventoryToolbar
                icon={Plug}
                title="Integrations"
                primary={
                    <Link
                        to="/jobs"
                        search={{ history: "code" }}
                        hash="history"
                        className="inline-flex min-h-11 items-center gap-1.5 rounded-lg text-sm font-medium text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300 @max-[17rem]/inventory-tools:text-xs"
                    >
                        Code history <OpenArrow />
                    </Link>
                }
            />
            <div className="space-y-3 p-4 sm:p-5">
                <QueryStatus query={status} label="Loading integrations…" />
                {status.isSuccess && integrations?.length === 0 && (
                    <EmptyState message="No integrations available." />
                )}
                <ul className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,22rem),1fr))] gap-3 empty:hidden">
                    {integrations?.map((integration) => {
                        const control = controls?.find(
                            (entry) => entry.key === integration.key
                        );
                        const pause = pauseDetails(control);
                        let label: string;
                        if (status.isError) label = "Stale";
                        else if (!integration.configured) label = "Not configured";
                        else if (!control) label = "Status unavailable";
                        else if (!control.enabled) label = "Paused";
                        else if (!integration.ready) label = "Offline";
                        else if (integration.message) label = "Needs attention";
                        else if (integration.lastSuccessAt) label = "Connected";
                        else label = "Ready";
                        return (
                            <CatalogRow
                                feedback={
                                    ((enable.variables?.key === integration.key &&
                                        enable.error) ||
                                        integration.message) && (
                                        <>
                                            {integration.message && (
                                                <Notice tone="warning">
                                                    {integration.message}
                                                </Notice>
                                            )}
                                            {enable.variables?.key === integration.key &&
                                                enable.error && (
                                                    <ErrorNotice error={enable.error} />
                                                )}
                                        </>
                                    )
                                }
                                key={integration.key}
                                title={integration.title}
                                icon={integrationIcons[integration.key] ?? Plug}
                                meta={
                                    control &&
                                    !status.isError &&
                                    (control.enabled ? "Access enabled" : "Access paused")
                                }
                                status={
                                    <Badge tone={integrationTone(label)}>{label}</Badge>
                                }
                                description={integration.description}
                                actions={
                                    control &&
                                    (control.enabled || integration.configured) && (
                                        <MiraControlButton
                                            control={control}
                                            title={integration.title}
                                            enable={enable}
                                            disabled={
                                                !control.enabled &&
                                                (!integration.ready || status.isError)
                                            }
                                        />
                                    )
                                }
                            >
                                {pause}
                            </CatalogRow>
                        );
                    })}
                </ul>
            </div>
        </>
    );
}

function integrationTone(label: string) {
    if (label === "Ready" || label === "Connected") return "positive";
    return ["Offline", "Needs attention", "Status unavailable", "Stale"].includes(label)
        ? "warning"
        : "neutral";
}
