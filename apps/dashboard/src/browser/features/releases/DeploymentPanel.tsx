import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    Button,
    buttonStyles,
    ErrorNotice,
    queryRefresh,
    QueryStatus,
    SectionHeader,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ListChecks, Rocket, Square } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { RelatedLink } from "../../layout/RelatedLink";
import { useOperation } from "../operations/useOperation";
import { DeploymentDialog } from "./DeploymentDialog";
import { DeploymentPolicyControl } from "./DeploymentPolicyControl";

const labels: Record<string, string> = {
    waiting: "Waiting for active work",
    submitting: "Starting deployment",
    running: "Deploying",
    succeeded: "Deployed",
    failed: "Deployment failed",
    cancelled: "Cancelled",
    unknown: "Recovery required",
    queuedTools: "Tools queued",
    installingTools: "Installing tools",
    incomplete: "Incomplete",
};
const tones: Record<string, "positive" | "warning" | "danger" | "info"> = {
    succeeded: "positive",
    failed: "danger",
    waiting: "info",
    submitting: "info",
    running: "info",
    unknown: "warning",
    queuedTools: "info",
    installingTools: "info",
    incomplete: "warning",
};

/**
 * Show confirmed release deployment and its durable result across dashboard restarts.
 * @param props - Running version and the operator's optional pre-release selection.
 * @returns Shared release controls with full-width actions on narrow cards.
 */
export function DeploymentPanel({
    dashboardVersion,
    prerelease,
    unavailable,
}: {
    readonly dashboardVersion: string;
    readonly prerelease: string;
    readonly unavailable: boolean;
}) {
    const query = useQuery({
        queryKey: ["operations", "deployment"],
        queryFn: ({ signal }) =>
            api.releases.deployment.overview.query(undefined, { signal }),
        ...queryRefresh("fast"),
        retry: false,
    });
    const cancel = useOperation(
        (input: ToolContracts["ops_releases_deployment_cancel"]["input"], signal) =>
            api.releases.deployment.cancel.mutate(input, { signal })
    );
    const [selected, setSelected] = useState<{
        id: string;
        label: string;
        prerelease: string;
    }>();
    const active = query.data?.history.find((entry) => entry.active);
    const run = active ?? query.data?.history[0];
    const tools = run?.toolsState;
    const busy = tools === "queued" || tools === "running";
    let state: string | undefined = run?.state;
    if (tools === "queued") state = "queuedTools";
    else if (tools === "running") state = "installingTools";
    else if (tools && tools !== "succeeded") state = "incomplete";
    const previousDeployment =
        run?.state === "succeeded" && !run.active && run.version !== dashboardVersion;
    const targets = query.data?.targets ?? [];
    if (targets.length === 0 && query.data?.history.length === 0) return null;
    return (
        <div className="space-y-3">
            <QueryStatus query={query} label="Loading deployment status…" />
            {cancel.isError && <ErrorNotice error={cancel.error} />}
            {targets.map((target) => (
                <div
                    key={target.id}
                    className="@container/deployment space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4 text-sm"
                >
                    <div className="grid items-center gap-3 @min-[40rem]/deployment:grid-cols-[minmax(0,1fr)_auto]">
                        <SectionHeader icon={Rocket} title={target.label} />
                        <div className="flex w-full flex-col gap-2 @min-[40rem]/deployment:w-auto @min-[40rem]/deployment:flex-row">
                            <Button
                                icon={Rocket}
                                disabled={
                                    Boolean(active) ||
                                    busy ||
                                    query.isError ||
                                    unavailable
                                }
                                onClick={() =>
                                    setSelected({
                                        id: target.id,
                                        label: target.label,
                                        prerelease,
                                    })
                                }
                            >
                                {prerelease ? "Deploy pre-release" : "Deploy release"}
                            </Button>
                        </div>
                    </div>
                    <DeploymentPolicyControl
                        label={targets.length > 1 ? target.label : ""}
                        policy={target.policy}
                        previewSelected={Boolean(prerelease)}
                    />
                </div>
            ))}
            {run && state && (
                <output className="block space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4 text-sm">
                    <SectionHeader
                        icon={Rocket}
                        title={
                            previousDeployment
                                ? `Previous dashboard deployment · ${run.version}`
                                : `Release ${run.version}`
                        }
                        badge={
                            <Badge tone={tones[state] ?? "neutral"}>
                                {labels[state] ?? "Checking deployment"}
                            </Badge>
                        }
                        actions={
                            run.state === "waiting" ? (
                                <Button
                                    icon={Square}
                                    variant="secondary"
                                    busy={cancel.isPending}
                                    onClick={() =>
                                        void cancel
                                            .mutateAsync({ id: run.id })
                                            .catch(() => {})
                                    }
                                >
                                    Cancel deployment
                                </Button>
                            ) : undefined
                        }
                    />
                    {run.message && (
                        <p className="wrap-anywhere text-primary-300">{run.message}</p>
                    )}
                    {run.toolsJob && (
                        <div className="flex justify-end">
                            <RelatedLink
                                detail={{ kind: "job", id: run.toolsJob }}
                                className={buttonStyles({
                                    variant: "secondary",
                                    size: "sm",
                                })}
                            >
                                <ListChecks size={16} aria-hidden="true" />
                                View tools job
                            </RelatedLink>
                        </div>
                    )}
                </output>
            )}
            {selected && (
                <DeploymentDialog
                    target={selected}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </div>
    );
}
