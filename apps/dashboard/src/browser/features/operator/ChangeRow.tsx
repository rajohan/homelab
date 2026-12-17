import { Badge, FeedRow, Timestamp } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Bot, CheckCheck, History, Radio, SlidersHorizontal } from "lucide-react";

import { useDetailLink } from "../../layout/detailLink";
import { incidentTitle } from "../alerts/incidentTitle";
import { resourceLabel } from "../operations/resourceLabel";
import type { Change } from "./useChangeFeed";

function destination(reason: string) {
    if (reason.startsWith("worker.")) return { to: "/jobs", hash: "workers" } as const;
    if (reason.startsWith("jobs.")) return { to: "/jobs", hash: "schedules" } as const;
    return {
        to: "/updates" as const,
        hash: reason.startsWith("updates.") ? "software" : "releases",
    };
}

function stateTone(value: string) {
    if (["succeeded", "resolved", "completed", "confirmed"].includes(value))
        return "positive";
    if (["failed", "timed_out"].includes(value)) return "danger";
    if (["incomplete", "opened", "needs_attention", "interrupted"].includes(value))
        return "warning";
    return "neutral";
}

/** Show the reported outcome and its actual actor without inferring that a completed run fixed an incident.
 * @returns A linked timeline row that opens the authoritative record. */
export function ChangeRow({ row }: { readonly row: Change }) {
    const detail = useDetailLink();
    const incident = row.kind === "opened" || row.kind === "resolved";
    const policy = row.kind === "policy";
    const kind = row.kind === "agent" ? "agent" : "job";
    const Icon =
        (
            {
                agent: Bot,
                opened: Radio,
                resolved: CheckCheck,
                policy: SlidersHorizontal,
            } as Record<string, typeof Bot>
        )[row.kind] ?? History;
    let title = row.title;
    if (incident) title = incidentTitle(title);
    if (policy) title = resourceLabel(title.replaceAll(/[_.]/gu, " "));
    const outcome = resourceLabel(row.outcome.replaceAll("_", " "));
    const tone = stateTone(row.outcome);
    let note = incident
        ? row.reason
              .split(" · ")
              .map((part) => resourceLabel(part))
              .join(" · ")
        : row.reason;
    if (row.kind === "job" || policy)
        note = resourceLabel(row.reason.replaceAll(/[._]+/gu, " "));
    if (policy && row.reason === "worker") note = "";
    if (row.reason === "backups.control") note = "PBS";
    if (row.actor === "Monitoring" && !note) note = "Incident";
    return (
        <FeedRow
            render={(props) =>
                policy ? (
                    <Link {...props} {...destination(row.title)} />
                ) : (
                    <Link
                        {...props}
                        {...detail({ kind: incident ? "incident" : kind, id: row.id })}
                    />
                )
            }
            icon={<Icon size={18} className="text-accent-300" aria-hidden="true" />}
            status={<Badge tone={tone}>{outcome}</Badge>}
            detail={
                <span className="block min-w-0 space-y-0.5">
                    <span className="line-clamp-1">
                        {[row.actor, note].filter(Boolean).join(" · ")}
                    </span>
                    <Timestamp value={row.at} />
                </span>
            }
        >
            <strong className="line-clamp-2">{title}</strong>
        </FeedRow>
    );
}
