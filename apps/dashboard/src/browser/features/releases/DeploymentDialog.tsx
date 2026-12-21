import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { buttonStyles, ConfirmDialog, ErrorNotice, LoadingState } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, House, Server } from "lucide-react";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { waitForJob } from "../jobs/waitForJob";
import { resourceLabel } from "../operations/resourceLabel";
import { useOperation } from "../operations/useOperation";

/**
 * Check the selected deployment before confirming its frozen release with shared identity verification.
 * @param props - Configured deployment target and cancellation callback.
 * @returns The shared deployment-impact dialog.
 */
export function DeploymentDialog({
    target,
    onClose,
}: {
    readonly target: { id: string; label: string; prerelease?: string };
    readonly onClose: () => void;
}) {
    const [requestId] = useState(() => crypto.randomUUID());
    const preparationId = useRef(requestId);
    const selection = target.prerelease ? { prerelease: target.prerelease } : {};
    const query = useQuery({
        queryKey: ["release-preparation", target.id, target.prerelease, requestId],
        queryFn: async ({ signal }) => {
            const { id } = await api.jobs.run.mutate(
                {
                    action: `homelab.prepare.${target.id}`,
                    requestId: preparationId.current,
                    payload: selection,
                },
                { signal }
            );
            await waitForJob(id, signal);
            const overview = await api.releases.deployment.overview.query(undefined, {
                signal,
            });
            const plan = overview.targets.find((entry) => entry.id === target.id);
            const version = plan?.publication?.version ?? plan?.version;
            if (
                version &&
                (target.prerelease
                    ? version !== target.prerelease
                    : version.includes("-"))
            )
                throw new Error(
                    "Another release was prepared. Close this dialog and check your selection again."
                );
            if (plan?.publication && !overview.history.some((entry) => entry.active)) {
                // A new read is safe only after the previous check completed.
                if (plan.publication.state === "publishing")
                    preparationId.current = crypto.randomUUID();
                return { plan: null, publication: plan.publication };
            }
            if (
                overview.history.some((entry) => entry.active) ||
                !plan?.version ||
                !plan.revision
            )
                throw new Error(
                    "The current release could not be prepared. Close this dialog and try again."
                );
            return {
                plan: {
                    version: plan.version,
                    revision: plan.revision,
                    repair: plan.repair,
                    tools: plan.tools,
                },
                publication: null,
            };
        },
        refetchInterval: (query) =>
            query.state.status !== "error" &&
            query.state.data?.publication?.state === "publishing"
                ? 15_000
                : false,
        staleTime: Infinity,
        refetchOnWindowFocus: false,
        retry: false,
    });
    const plan = query.data?.plan;
    const publication = query.data?.publication;
    const disabled =
        query.isPending ||
        query.isFetching ||
        query.isError ||
        !plan ||
        plan.repair?.canStop === false;
    const operation = useOperation(
        (input: ToolContracts["ops_releases_deployment_request"]["input"], signal) =>
            api.releases.deployment.request.mutate(input, { signal })
    );
    const repair = useOperation(
        async (
            input: ToolContracts["ops_releases_deployment_stopMira"]["input"],
            signal
        ) => {
            const { id } = await api.releases.deployment.stopMira.mutate(input, {
                signal,
            });
            await waitForJob(id, signal);
        }
    );
    const action = target.prerelease ? "Deploy pre-release" : "Deploy release";
    const deployTitle = plan ? `Deploy ${plan.version}?` : action;
    const impact = plan?.tools
        ? `Update ${target.label} and the listed tools.`
        : `Update ${target.label} after active work finishes.`;
    const deployDescription = plan
        ? impact
        : "Checking the release and current services before confirmation.";
    return (
        <ConfirmDialog
            title={plan?.repair ? "Mira is unresponsive" : deployTitle}
            description={
                plan?.repair
                    ? `Restore the deployment workflow for ${target.label}.`
                    : deployDescription
            }
            confirmLabel={plan?.repair ? "Stop Mira and recheck" : action}
            confirmDisabled={disabled}
            onClose={onClose}
            onConfirm={async () => {
                if (disabled || !plan)
                    throw new Error("The release checks are not complete.");
                const confirmation = {
                    ...selection,
                    target: target.id,
                    revision: plan.revision,
                    ...(plan.tools && { includeTools: true }),
                };
                if (plan.repair) {
                    try {
                        await repair.mutateAsync({
                            ...confirmation,
                            requestId: preparationId.current,
                        });
                    } finally {
                        preparationId.current = crypto.randomUUID();
                        await query.refetch();
                    }
                    return;
                }
                await operation.mutateAsync({
                    ...confirmation,
                    requestId,
                });
                onClose();
            }}
        >
            {!publication && (query.isPending || query.isFetching) && (
                <LoadingState label="Checking the release and current services…" />
            )}
            {!query.isError && publication?.state === "publishing" && (
                <LoadingState
                    label={`Release ${publication.version} is still publishing. Checking automatically…`}
                />
            )}
            {publication && publication.state !== "publishing" && (
                <ErrorNotice
                    error={
                        new Error(
                            publication.state === "failed"
                                ? `Release ${publication.version} could not be published. Inspect the release build before trying again.`
                                : `Release ${publication.version} is missing verified packages. Inspect the release build before trying again.`
                        )
                    }
                />
            )}
            {publication?.buildUrl && (
                <a
                    className={buttonStyles({
                        variant: "secondary",
                        size: "sm",
                        fullWidth: true,
                    })}
                    href={publication.buildUrl}
                    target="_blank"
                    rel="noreferrer"
                >
                    <ExternalLink size={16} aria-hidden="true" className="shrink-0" />
                    View release build
                </a>
            )}
            {query.isError && <ErrorNotice error={query.error} />}
            {plan?.repair ? (
                <p className="text-sm text-primary-300">
                    {plan.repair.canStop
                        ? "The reviewed Mira container is running without a heartbeat. No active work was found. Stop Mira to recheck the host, then confirm the release."
                        : "Active work or cleanup is still recorded. Resolve it before stopping Mira and prepare the release again."}
                </p>
            ) : (
                <p className="text-sm text-primary-300">
                    The dashboard and Mira will be briefly unavailable. Queued work is
                    preserved. A database backup is taken before migration, and the host
                    verifies the services before work resumes.
                </p>
            )}
            {plan?.tools && !plan.repair && (
                <div className="divide-y divide-primary-700 rounded-xl border border-primary-700 bg-surface-card px-3 text-sm">
                    {[
                        {
                            icon: Server,
                            title: "Linux host tools",
                            names: plan.tools.hosts.map(resourceLabel),
                        },
                        {
                            icon: House,
                            title: "Home Assistant programs",
                            names: plan.tools.programs,
                        },
                    ].map(
                        ({ icon: Icon, title, names }) =>
                            names.length > 0 && (
                                <div
                                    key={title}
                                    className="grid grid-cols-[auto_minmax(0,1fr)] items-start gap-x-2 gap-y-1 py-3"
                                >
                                    <Icon
                                        size={16}
                                        aria-hidden="true"
                                        className="mt-0.5 text-accent-300"
                                    />
                                    <span className="font-medium">
                                        {title} · {names.length}
                                    </span>
                                    <span className="col-start-2 wrap-anywhere text-primary-300">
                                        {names.join(", ")}
                                    </span>
                                </div>
                            )
                    )}
                </div>
            )}
        </ConfirmDialog>
    );
}
