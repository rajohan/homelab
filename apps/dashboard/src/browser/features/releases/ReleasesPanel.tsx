import { releasePublicationState } from "@homelab/contracts/deployment";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    buttonStyles,
    EmptyState,
    ErrorNotice,
    LoadingState,
    queryRefresh,
    QueryStatus,
    RefreshButton,
    SectionPanel,
    Select,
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
import { useState } from "react";

import { api } from "../../api/client";
import { useJobOperation } from "../jobs/useJobOperation";
import { waitForJob } from "../jobs/waitForJob";
import { useExpired } from "../operations/useExpired";
import { useOperation } from "../operations/useOperation";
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
    const [prerelease, setPrerelease] = useState("");
    const inspect = useOperation(async (version: string, signal) => {
        const { id } = await api.jobs.run.mutate(
            {
                action: "homelab.release",
                payload: { prerelease: version },
                requestId: crypto.randomUUID(),
            },
            { signal }
        );
        await waitForJob(id, signal);
        await query.refetch({ throwOnError: true });
    });
    const data = query.data;
    const stable = data?.release;
    const versions = stable?.value.prereleases ?? [];
    const choices =
        prerelease && !versions.includes(prerelease)
            ? [prerelease, ...versions]
            : versions;
    const selectable = choices.length > 0;
    // A preview check in another tab may replace the single cached preview.
    // Never show its files, or stable files, under this tab's selection.
    const preview =
        data?.prerelease?.value.version === prerelease ? data.prerelease : null;
    const release = prerelease ? preview : stable;
    const checking = inspect.isPending && Boolean(prerelease);
    const failed = prerelease ? inspect.isError : refresh.isError;
    const expiresAt = Date.parse(release?.expiresAt ?? "");
    const expired = useExpired(expiresAt);
    const fresh = release?.fresh && !query.isError && !expired && !checking && !failed;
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
    const empty = data?.configured
        ? "No release information yet. Refresh to check."
        : "Release checks are not configured.";
    const refreshButton = (
        <RefreshButton
            aria-label="Refresh release"
            title="Refresh release"
            size={selectable ? "field" : "md"}
            className={
                selectable
                    ? "@max-[32rem]/section-header:size-11 @max-[32rem]/section-header:p-0 @max-[32rem]/section-header:[&>span]:sr-only"
                    : undefined
            }
            pending={refresh.isPending || checking}
            onClick={() => {
                if (prerelease) void inspect.mutateAsync(prerelease).catch(() => {});
                else
                    void refresh
                        .mutateAsync({
                            action: "homelab.release",
                            requestId: crypto.randomUUID(),
                        })
                        .catch(() => {});
            }}
        >
            Refresh release
        </RefreshButton>
    );
    return (
        <SectionPanel
            id="homelab-release"
            className="@container"
            title="Releases"
            icon={PackageCheck}
            actions={
                data?.configured &&
                (selectable ? (
                    <div className="flex min-w-0 items-center gap-2">
                        <Select
                            compact
                            icon={Tag}
                            className="w-36 gap-2 @max-[22rem]/section-header:w-28 @max-[22rem]/section-header:[&>svg:first-child]:hidden"
                            label="Release version"
                            value={prerelease}
                            disabled={refresh.isPending}
                            options={[
                                {
                                    value: "",
                                    label: `Stable · ${stable?.value.version ?? "Latest"}`,
                                    selected: "Stable",
                                },
                                ...choices.map((version) => ({
                                    value: version,
                                    label: version,
                                    selected: "Pre-release",
                                })),
                            ]}
                            onChange={(version) => {
                                if (version === prerelease) return;
                                setPrerelease(version);
                                if (version)
                                    void inspect.mutateAsync(version).catch(() => {});
                                else inspect.reset();
                            }}
                        />
                        {refreshButton}
                    </div>
                ) : (
                    refreshButton
                ))
            }
        >
            <QueryStatus query={query} label="Loading release status…" />
            {failed && <ErrorNotice error={prerelease ? inspect.error : refresh.error} />}
            {data && (
                <>
                    {checking && (
                        <LoadingState label={`Checking pre-release ${prerelease}…`} />
                    )}
                    {!checking && release && (
                        <section
                            className="relative grid min-w-0 items-center gap-4 overflow-hidden rounded-xl border border-primary-700 bg-linear-to-r from-accent-500/10 to-transparent p-4 @min-[44rem]:grid-cols-[minmax(0,1fr)_auto]"
                            aria-label={
                                prerelease
                                    ? "Selected pre-release"
                                    : "Latest stable release"
                            }
                        >
                            <div className="grid min-w-0 gap-2">
                                <div className="grid min-w-0 grid-cols-[auto_minmax(0,1fr)] items-start gap-2.5">
                                    <ReleaseIcon
                                        className={
                                            fresh && publishing
                                                ? "mt-0.5 text-accent-300 motion-safe:animate-spin @lg:mt-1"
                                                : "mt-0.5 text-accent-300 @lg:mt-1"
                                        }
                                        size={22}
                                        aria-hidden="true"
                                    />
                                    <div className="flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1.5">
                                        <h3 className="min-w-0 text-xl font-semibold tracking-tight wrap-anywhere text-primary-50 tabular-nums @lg:text-2xl">
                                            <span className="sr-only">Release </span>
                                            {release.value.version}
                                        </h3>
                                        <Badge
                                            tone={fresh ? tone[publication] : "warning"}
                                        >
                                            {fresh ? verification : "Stale"}
                                        </Badge>
                                    </div>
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
                    )}
                    {!checking && !release && !failed && (
                        <EmptyState
                            message={
                                prerelease
                                    ? `Refresh to check pre-release ${prerelease}.`
                                    : empty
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
            {data && (
                <DeploymentPanel
                    dashboardVersion={data.dashboard}
                    prerelease={prerelease}
                    unavailable={Boolean(
                        prerelease &&
                        (!fresh || (!publishing && publication !== "verified"))
                    )}
                />
            )}
            {data?.computersAvailable && !query.isError && (
                <WindowsRelease
                    data={data}
                    release={release ?? null}
                    prerelease={prerelease}
                    checking={checking}
                    expiresAt={fresh ? expiresAt : null}
                    refresh={() => {
                        if (prerelease)
                            void inspect.mutateAsync(prerelease).catch(() => {});
                        else void query.refetch();
                    }}
                />
            )}
        </SectionPanel>
    );
}
