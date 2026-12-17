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
    SectionPanel,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import {
    Bot,
    Boxes,
    ExternalLink,
    GitCommitHorizontal,
    LayoutDashboard,
    LoaderCircle,
    PackageCheck,
    ShieldCheck,
    Tag,
} from "lucide-react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { useExpired } from "../operations/useExpired";
import { DeploymentPanel } from "./DeploymentPanel";
import { WindowsRelease } from "./WindowsRelease";

function observedVersions(data: ToolContracts["ops_releases_overview"]["unpagedOutput"]) {
    const miraReady = data.mira?.online && data.mira.ready;
    return [
        {
            label: "Dashboard",
            icon: LayoutDashboard,
            version: data.dashboard || "Version unavailable",
            warning: !data.dashboard,
        },
        {
            label: "Workers",
            icon: Boxes,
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
            icon: ShieldCheck,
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
            icon: Bot,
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
        verified: "Verified",
        publishing: "Publishing",
        failed: "Publication failed",
        unverified: "Not verified",
    }[publication];
    const tone = {
        verified: "positive",
        publishing: "info",
        failed: "danger",
        unverified: "warning",
    } as const;
    const ReleaseIcon = fresh && publishing ? LoaderCircle : Tag;
    return (
        <SectionPanel
            id="homelab-release"
            className="@container"
            title="Releases"
            icon={PackageCheck}
            actions={
                data?.configured && (
                    <RefreshButton
                        pending={refresh.isPending}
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
                )
            }
        >
            <QueryStatus query={query} label="Loading release status…" />
            {refresh.isError && <ErrorNotice error={refresh.error} />}
            {data && (
                <>
                    {release ? (
                        <section
                            className="relative grid min-w-0 items-center gap-4 overflow-hidden rounded-xl border border-primary-700 bg-linear-to-r from-accent-500/10 to-transparent p-4 @min-[44rem]:grid-cols-[minmax(0,1fr)_auto]"
                            aria-label="Latest release"
                        >
                            <div className="grid min-w-0 gap-2">
                                <div className="flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-2">
                                    <h3 className="flex min-w-0 items-center gap-2.5 text-xl font-semibold tracking-tight wrap-anywhere text-primary-50 tabular-nums @lg:text-2xl">
                                        <ReleaseIcon
                                            className={
                                                fresh && publishing
                                                    ? "shrink-0 text-accent-300 motion-safe:animate-spin"
                                                    : "shrink-0 text-accent-300"
                                            }
                                            size={22}
                                            aria-hidden="true"
                                        />
                                        <span>
                                            <span className="sr-only">Release </span>
                                            {release.value.version}
                                        </span>
                                    </h3>
                                    <Badge tone={fresh ? tone[publication] : "warning"}>
                                        {fresh ? verification : "Stale"}
                                    </Badge>
                                </div>
                                <div className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 text-xs text-primary-300">
                                    {release.value.revision && (
                                        <span
                                            title={release.value.revision}
                                            className="inline-flex min-w-0 items-center gap-2 font-mono wrap-anywhere"
                                        >
                                            <GitCommitHorizontal
                                                aria-hidden="true"
                                                size={17}
                                                className="shrink-0 text-primary-400"
                                            />
                                            <span className="sr-only">Revision </span>
                                            {release.value.revision.slice(0, 8)}
                                        </span>
                                    )}
                                    <span className="flex min-w-0 flex-wrap items-center gap-x-1.5">
                                        Checked <Timestamp value={release.capturedAt} />
                                    </span>
                                </div>
                            </div>
                            <div className="flex min-w-0 flex-wrap gap-2 *:flex-auto @min-[44rem]:*:flex-none">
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
                                        View build
                                    </a>
                                )}
                            </div>
                        </section>
                    ) : (
                        <EmptyState
                            message={
                                data.configured
                                    ? "No release information yet. Refresh to check."
                                    : "Release checks are not configured."
                            }
                        />
                    )}
                    <dl
                        aria-label="Observed versions"
                        className="grid grid-cols-2 gap-2 @min-[40rem]:grid-cols-4"
                    >
                        {observedVersions(data).map(
                            ({ label, icon: Icon, version, warning }) => (
                                <div
                                    key={label}
                                    className="min-w-0 space-y-1.5 rounded-xl border border-primary-700 bg-surface-card p-3 text-sm @min-[40rem]:px-4"
                                >
                                    <dt className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs font-medium text-primary-300 @min-[40rem]:text-sm">
                                        <Icon
                                            size={17}
                                            className="shrink-0 text-accent-300"
                                            aria-hidden="true"
                                        />
                                        {label}
                                    </dt>
                                    <dd
                                        className="font-semibold wrap-anywhere text-primary-100 tabular-nums data-warning:text-amber-300"
                                        data-warning={
                                            warning || query.isError || undefined
                                        }
                                    >
                                        {version}
                                    </dd>
                                </div>
                            )
                        )}
                    </dl>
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
