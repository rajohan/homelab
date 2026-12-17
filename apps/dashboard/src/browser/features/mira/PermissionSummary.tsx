import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { Badge, DetailSection, queryRefresh, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ShieldCheck } from "lucide-react";

import { api } from "../../api/client";

type Selection = ToolContracts["mira_agents_access"]["input"];
type Item = readonly [string, boolean, string?];

/** Inspect policy using the current lease for live work, or the selected hypothetical parent chain in Settings.
 * @param props - An owned run or a path of up to three saved specialists.
 * @returns Permissions for the final recipient and any narrower parent constraints. */
export function PermissionSummary({ selection }: { readonly selection: Selection }) {
    const query = useQuery({
        queryKey: ["operations", "mira", "agents", "permissions", selection],
        queryFn: ({ signal }) => api.mira.agents.access.query(selection, { signal }),
        ...queryRefresh("normal"),
        retry: false,
        gcTime: 0,
    });
    const data = query.isError ? undefined : query.data;
    const results: Item[] = data
        ? [
              ["Edit tasks", data.work],
              ["Edit calendar", data.calendar],
              ["Create reports", data.reports],
              ["Edit code", data.code, "With workspace"],
              ["Delegate", data.delegation],
              ["Search the web", data.webSearch],
              ["Request browser", data.browser],
          ]
        : [];
    if (typeof data?.memory === "boolean") results.push(["Search memory", data.memory]);
    if (typeof data?.history === "boolean")
        results.push(["Search chat history", data.history]);
    const operations: Item[] = data
        ? [
              ["Infrastructure", data.infrastructure, "Read"],
              ["Incidents", data.incidents, "Read"],
              ["Jobs", data.jobs, "Read"],
              ["Software inventory", data.updates, "Read"],
              ["Backups", data.backups, "Read"],
              ["Request updates", data.submitUpdate, "Policy checks"],
              ["Request restart", data.requestRestart, "Proposal only"],
              ["Manage backups", data.requestBackup, "Proposal only"],
          ]
        : [];
    return (
        <DetailSection icon={ShieldCheck} title="Effective access">
            <QueryStatus
                query={query}
                source="Agent access"
                label="Checking permissions…"
            />
            {data && (
                <div className="space-y-3 text-sm wrap-anywhere">
                    <div className="flex flex-wrap items-center gap-2">
                        <Badge tone="info">{data.mode}</Badge>
                        {data.path.length > 0 && (
                            <span className="font-medium text-primary-100">
                                {data.path.map((s) => s.name).join(" → ")}
                            </span>
                        )}
                    </div>
                    {data.path.map((step, index) => {
                        const limits = [
                            !step.changes && "record changes",
                            !step.code && "code edits",
                        ]
                            .filter(Boolean)
                            .join(" and ");
                        if (!limits) return null;
                        return (
                            <p
                                key={`${step.name}-${index}`}
                                className="text-xs leading-relaxed text-primary-300"
                            >
                                {step.name} blocks {limits}
                                {step.inherited ? " through the earlier assignment" : ""}.
                            </p>
                        );
                    })}
                    {[
                        { title: "Workspace", items: results },
                        { title: "Operations", items: operations },
                    ].map(({ title, items }) => (
                        <div key={title} className="space-y-2">
                            <h4 className="text-sm font-medium text-primary-100">
                                {title}
                            </h4>
                            {title === "Operations" && !data.dashboard ? (
                                <p className="rounded-lg border border-primary-700 bg-surface-card p-3 text-primary-300">
                                    No current dashboard connection for this context.
                                </p>
                            ) : (
                                <dl className="divide-y divide-primary-800 overflow-clip rounded-lg border border-primary-700">
                                    {items.map(([name, allowed, label]) => (
                                        <div
                                            key={name}
                                            className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 px-3 py-2"
                                        >
                                            <dt className="text-primary-300">{name}</dt>
                                            <dd>
                                                <Badge
                                                    tone={
                                                        allowed ? "positive" : "neutral"
                                                    }
                                                >
                                                    {allowed
                                                        ? (label ?? "Allowed")
                                                        : "Blocked"}
                                                </Badge>
                                            </dd>
                                        </div>
                                    ))}
                                </dl>
                            )}
                        </div>
                    ))}
                    <p className="text-xs leading-relaxed text-primary-400">
                        Tools still check availability and scope at use. Review steps have
                        read access only. Proposals require your confirmation.
                    </p>
                </div>
            )}
        </DetailSection>
    );
}
