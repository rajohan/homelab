import { releasePublicationState } from "@homelab/contracts/deployment";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    buttonStyles,
    EmptyState,
    ErrorNotice,
    queryRefresh,
    QueryStatus,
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

function observedVersions(data: ToolContracts["ops_releases_overview"]["unpagedOutput"]) {
    const miraReady = data.mira?.online && data.mira.ready;
    return [
        { label: "Dashboard", version: data.dashboard },
        {
            label: "Workers",
            version:
                data.workers
                    .map((worker) =>
                        worker.online
                            ? worker.version
                            : worker.version + " (not responding)"
                    )
                    .join(", ") || "No workers available",
            warning:
                data.workers.length === 0 ||
                data.workers.some((worker) => !worker.online),
        },
        {
            label: "Auth",
            version:
                data.auth
                    .map((auth) =>
                        auth.stale ? auth.version + " (outdated)" : auth.version
                    )
                    .join("; ") || "Version unavailable",
            warning: data.auth.length === 0 || data.auth.some((auth) => auth.stale),
        },
        {
            label: "Mira",
            version: data.mira
                ? data.mira.version + (miraReady ? "" : " (not ready)")
                : "Version unavailable",
            warning: !miraReady,
        },
    ];
}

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
            <QueryStatus query={query} label="Loading release status…" />
            {refresh.isError && <ErrorNotice error={refresh.error} />}
            {data && (
                <>
                    <dl
                        aria-label="Observed versions"
                        className="grid grid-cols-2 gap-1 rounded-lg bg-primary-800/65 p-1.5 text-sm @2xl:grid-cols-4"
                    >
                        {observedVersions(data).map(({ label, version, warning }) => (
                            <div
                                key={label}
                                className="min-w-0 px-2 py-1.5 @min-[30rem]:px-3"
                            >
                                <dt className="text-xs font-medium text-primary-300">
                                    {label}
                                </dt>
                                <dd
                                    data-warning={warning || undefined}
                                    className="mt-1 font-semibold wrap-anywhere tabular-nums data-warning:text-amber-300"
                                >
                                    {version}
                                </dd>
                            </div>
                        ))}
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
                        <EmptyState
                            message={
                                data.configured
                                    ? "No release information yet. Refresh to check."
                                    : "Release checks are not configured."
                            }
                        />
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
