import { ErrorNotice, LoadingState, queryRefresh, ScrollList } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { PolicyGroupControl } from "./PolicyGroupControl";
import { UpdatePolicyControl } from "./UpdatePolicyControl";

/**
 * Show only explicitly configured installation targets for the selected source.
 * @param props - Source currently selected in Updates.
 * @returns Independent per-target policy controls, all disabled until operator consent.
 */
export function AutomaticUpdates({
    source,
    category,
    sourceLabel,
}: {
    readonly source: string;
    readonly sourceLabel: string;
    readonly category: "software" | "toolchains";
}) {
    const query = useQuery({
        queryKey: ["operations", "updates", "policies"],
        queryFn: ({ signal }) => api.updates.policies.query(undefined, { signal }),
        ...queryRefresh("slow"),
        retry: false,
    });
    const policies = query.data ?? [];
    const local = policies.filter((policy) => policy.source === source);
    const targets = local.filter((policy) => policy.category === category);
    const hosts = Map.groupBy(local, (policy) => policy.host);
    if (query.isSuccess && policies.length === 0)
        return (
            <p className="text-sm text-primary-400">
                Automatic updates are not configured.
            </p>
        );
    return (
        <section className="space-y-3" aria-label="Automatic updates">
            <h3 className="text-sm font-semibold text-primary-100">Automatic updates</h3>
            {query.isPending && <LoadingState label="Loading update policies…" />}
            {query.isError && <ErrorNotice error={query.error} />}
            {policies.length > 0 && (
                <div className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-card px-4">
                    <PolicyGroupControl
                        label="All hosts"
                        host={null}
                        policies={policies}
                        disabled={query.isError}
                    />
                    {[...hosts].map(([host, group]) => (
                        <PolicyGroupControl
                            key={host}
                            label={
                                hosts.size === 1
                                    ? sourceLabel
                                    : group.map((policy) => policy.label).join(", ")
                            }
                            host={host}
                            policies={policies.filter((policy) => policy.host === host)}
                            disabled={query.isError}
                        />
                    ))}
                </div>
            )}
            {targets.length > 0 && (
                <ScrollList
                    label="Automatic update targets"
                    rows={targets}
                    getKey={(policy) => policy.target}
                    framed
                    renderItem={(policy) => (
                        <UpdatePolicyControl policy={policy} disabled={query.isError} />
                    )}
                />
            )}
            {query.isSuccess && targets.length === 0 && (
                <p className="rounded-lg border border-primary-700 bg-surface-empty p-4 text-sm text-primary-400">
                    No automatic update targets for this selection.
                </p>
            )}
        </section>
    );
}
