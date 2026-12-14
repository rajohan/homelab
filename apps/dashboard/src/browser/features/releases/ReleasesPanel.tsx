import { releasePublicationState } from "@homelab/contracts/deployment";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    buttonStyles,
    ErrorNotice,
    LoadingState,
    queryRefresh,
    RefreshButton,
    SectionHeader,
    SectionPanel,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, PackageCheck, Tag } from "lucide-react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { useExpired } from "../operations/useExpired";
import { DeploymentPanel } from "./DeploymentPanel";
import { WindowsRelease } from "./WindowsRelease";

/**
 * Separate the published Homelab release from the versions actually observed in deployment.
 * @returns Test/publication evidence and independently reported Auth, dashboard and worker versions.
 */
export function ReleasesPanel() {
    const query = useQuery({
        queryKey: ["operations", "releases"],
        queryFn: ({ signal }) => api.releases.overview.query(undefined, { signal }),
        ...queryRefresh("fast"),
        retry: false,
    });
    const refresh = useJobOperation(
        (input: ToolContracts["ops_jobs_run"]["input"], signal) =>
            api.jobs.run.mutate(input, { signal }),
        true
    );
    const data = query.data;
    const release = data?.release;
    const expiresAt = Date.parse(release?.expiresAt ?? "");
    const expired = useExpired(expiresAt);
    const fresh = release?.fresh && !query.isError && !expired;
    const publication = release ? releasePublicationState(release.value) : "unverified";
    const publishing = publication === "publishing";
    const verification = {
        verified: "Verified release",
        publishing: "Publishing",
        failed: "Publication failed",
        unverified: "Not verified",
    }[publication];
    const unverifiedTone = fresh && publishing ? "info" : "warning";
    return (
        <SectionPanel
            id="homelab-release"
            className="@container"
            title="Releases"
            icon={PackageCheck}
            actions={
                <RefreshButton
                    pending={refresh.isPending}
                    disabled={!data?.configured}
                    onClick={() =>
                        void refresh
                            .mutateAsync({
                                action: "homelab.release",
                                requestId: crypto.randomUUID(),
                            })
                            .catch(() => {})
                    }
                >
                    Refresh release
                </RefreshButton>
            }
        >
            {query.isPending && <LoadingState label="Loading release status…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {refresh.isError && <ErrorNotice error={refresh.error} />}
            {data && (
                <>
                    <dl className="grid gap-3 text-sm @min-[30rem]:grid-cols-2 @min-[54rem]:grid-cols-4">
                        <div className="space-y-2 rounded-lg border border-primary-700 bg-surface-card p-4">
                            <dt className="text-xs text-primary-400">Dashboard</dt>
                            <dd className="font-medium wrap-anywhere">
                                {data.dashboard}
                            </dd>
                        </div>
                        <div className="space-y-2 rounded-lg border border-primary-700 bg-surface-card p-4">
                            <dt className="text-xs text-primary-400">Workers</dt>
                            <dd className="font-medium wrap-anywhere">
                                {data.workers.length > 0
                                    ? data.workers
                                          .map(
                                              (worker) =>
                                                  `${worker.version}${worker.online ? "" : " (not responding)"}`
                                          )
                                          .join(", ")
                                    : "No workers available"}
                            </dd>
                        </div>
                        <div className="space-y-2 rounded-lg border border-primary-700 bg-surface-card p-4">
                            <dt className="text-xs text-primary-400">Auth</dt>
                            <dd className="font-medium wrap-anywhere">
                                {data.auth.length > 0
                                    ? data.auth
                                          .map(
                                              (auth) =>
                                                  `${auth.version}${auth.stale ? " (outdated)" : ""}`
                                          )
                                          .join("; ")
                                    : "Version unavailable"}
                            </dd>
                        </div>
                        <div className="space-y-2 rounded-lg border border-primary-700 bg-surface-card p-4">
                            <dt className="text-xs text-primary-400">Mira</dt>
                            <dd className="font-medium wrap-anywhere">
                                {data.mira
                                    ? `${data.mira.version}${data.mira.online && data.mira.ready ? "" : " (not ready)"}`
                                    : "Version unavailable"}
                            </dd>
                        </div>
                    </dl>
                    {release ? (
                        <div className="space-y-3 rounded-lg border border-primary-700 bg-surface-card p-4 text-sm">
                            <SectionHeader
                                title={`Release ${release.value.version}`}
                                icon={Tag}
                                badge={
                                    <Badge
                                        tone={
                                            fresh && release.value.verified
                                                ? "positive"
                                                : unverifiedTone
                                        }
                                    >
                                        {fresh ? verification : "Status outdated"}
                                    </Badge>
                                }
                                actions={
                                    <div className="flex w-full flex-col gap-2 min-[30rem]:w-auto min-[30rem]:flex-row">
                                        <a
                                            className={buttonStyles({
                                                variant: "secondary",
                                                size: "sm",
                                            })}
                                            href={release.value.url}
                                            target="_blank"
                                            rel="noreferrer"
                                        >
                                            <ExternalLink
                                                size={16}
                                                aria-hidden="true"
                                                className="shrink-0"
                                            />
                                            View release
                                        </a>
                                        {release.value.buildUrl && (
                                            <a
                                                className={buttonStyles({
                                                    variant: "secondary",
                                                    size: "sm",
                                                })}
                                                href={release.value.buildUrl}
                                                target="_blank"
                                                rel="noreferrer"
                                            >
                                                <ExternalLink
                                                    size={16}
                                                    aria-hidden="true"
                                                    className="shrink-0"
                                                />
                                                View release build
                                            </a>
                                        )}
                                    </div>
                                }
                            />
                        </div>
                    ) : (
                        <p className="rounded-lg border border-primary-700 bg-surface-empty p-4 text-sm text-primary-400">
                            {data.configured
                                ? "No release information yet. Refresh to check."
                                : "Release checks are not configured."}
                        </p>
                    )}
                </>
            )}
            {data && <DeploymentPanel dashboardVersion={data.dashboard} />}
            {data?.computersAvailable && !query.isError && (
                <WindowsRelease
                    data={data}
                    expiresAt={fresh ? expiresAt : null}
                    refresh={() => {
                        void query.refetch();
                    }}
                />
            )}
        </SectionPanel>
    );
}
