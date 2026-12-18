import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
    Archive,
    BellRing,
    Bot,
    Box,
    FileText,
    ListChecks,
    ListTodo,
    type LucideIcon,
    MessageSquare,
    PackageCheck,
    Radio,
    ScrollText,
    Server,
} from "lucide-react";
import { useEffect, useState } from "react";

import { api } from "../../api/client";
import { navigationGroups } from "../../layout/navigation";
import { incidentTitle } from "../alerts/incidentTitle";
import { applicationDirectory } from "../applications/applicationDirectory";
import { useApplicationControl } from "../applications/useApplicationControl";
import { useBackups } from "../backups/useBackups";
import { useInfrastructure } from "../infrastructure/useInfrastructure";
import { logSources } from "../logs/logSources";
import { taskStates } from "../mira/taskPresentation";
import { resourceLabel } from "../operations/resourceLabel";
import { updateInventoryQuery } from "../updates/updateInventoryQuery";
import { contextualRequest, prepareQuestion } from "./operatorContext";

type Result = {
    key: string;
    icon: LucideIcon;
    title: string;
    detail: string;
    open: () => void;
};
const records = {
    task: [ListTodo, "Task"],
    report: [FileText, "Report"],
    job: [ListChecks, "Job"],
    chat: [MessageSquare, "Chat"],
    incident: [BellRing, "Incident"],
} as const;

/** Combine named resources with the operator's private records and search the real log source directory.
 * @param input - Current search field. Never passed to the router.
 * @returns Available destinations and independent source failures, with an optional draft action. */
export function useWorkspaceSearch(input: string) {
    const navigate = useNavigate(),
        client = useQueryClient();
    const { inventory, query } = useInfrastructure();
    const control = useApplicationControl();
    const { jobs, catalog, targets } = useBackups();
    const sources = useQuery(logSources);
    const updates = useQuery(updateInventoryQuery);
    const term = input.trim(),
        q = term.toLowerCase();
    const [settled, setSettled] = useState("");
    useEffect(() => {
        const timeout = globalThis.setTimeout(() => setSettled(term), 190);
        return () => globalThis.clearTimeout(timeout);
    }, [term]);
    const ready = term.length > 0 && settled === term;
    const search = useQuery({
        queryKey: ["operator-search", ready ? term : ""],
        queryFn: ({ signal }) => api.workspace.search.query({ term }, { signal }),
        enabled: ready,
        gcTime: 0,
        retry: false,
        refetchOnWindowFocus: false,
    });
    const results: Result[] = [];
    const has = (...values: (string | undefined | null)[]) =>
        values.join(" ").toLowerCase().includes(q);
    for (const [to, title, icon] of navigationGroups.flat()) {
        if (has(title))
            results.push({
                key: to,
                title,
                icon,
                detail: "Page",
                open: () => void navigate({ to }),
            });
    }
    if (!term) return { results, loading: false, failed: [] };
    const resources: Result[] = [];
    for (const { name, id, kind } of inventory?.hosts ?? []) {
        if (has(name, kind))
            resources.push({
                key: "host-" + id,
                icon: Server,
                title: resourceLabel(name),
                detail: kind === "vm" ? "VM" : resourceLabel(kind),
                open: () =>
                    void navigate({
                        to: "/infrastructure",
                        search: { host: id },
                        hash: "hosts",
                    }),
            });
    }
    for (const item of applicationDirectory(
        inventory?.applications ?? [],
        control.containers
    )) {
        if (has(item.name, item.host, item.project))
            resources.push({
                key: "app-" + item.id,
                icon: Box,
                title: resourceLabel(item.name),
                detail: [resourceLabel(item.host), item.project]
                    .filter(Boolean)
                    .join(" · "),
                open: () =>
                    void navigate({
                        to: "/infrastructure",
                        search: { application: item.id },
                        hash: "applications",
                    }),
            });
    }
    for (const { name, host, id } of inventory?.services ?? []) {
        if (has(name, host, "check"))
            resources.push({
                key: "service-" + id,
                icon: Radio,
                title: resourceLabel(name),
                detail: ["Service check", resourceLabel(host)]
                    .filter(Boolean)
                    .join(" · "),
                open: () =>
                    void navigate({
                        to: "/infrastructure",
                        search: { check: id },
                        hash: "services",
                    }),
            });
    }
    const backup: Result[] = [];
    for (const { title, detail, key, group } of targets) {
        if (has(title, detail, group?.name, "backup"))
            backup.push({
                key: "backup-" + key,
                icon: Archive,
                title,
                detail: "Backup · " + detail,
                open: () =>
                    void navigate({
                        to: "/backups",
                        search: group ? { group: group.id } : { backup: key },
                        hash: "protection",
                    }),
            });
    }
    const software: Result[] = [];
    for (const { label, id } of updates.data ?? []) {
        if (has(label, id, "updates"))
            software.push({
                key: "updates-" + id,
                icon: PackageCheck,
                title: label,
                detail: "Updates",
                open: () =>
                    void navigate({
                        to: "/updates",
                        search: { source: id },
                        hash: "software",
                    }),
            });
    }
    const logs: Result[] = [];
    for (const { host, service } of sources.data?.sources ?? []) {
        if (has(service, host, "logs"))
            logs.push({
                key: JSON.stringify([host, service]),
                icon: ScrollText,
                title: resourceLabel(service),
                detail: "Logs · " + resourceLabel(host),
                open: () =>
                    void navigate({
                        to: "/logs",
                        search: { host, service, range: "1h" },
                    }),
            });
    }
    const rank = ({ title }: Result) => {
        const label = title.toLowerCase();
        if (label === q) return 0;
        return label.startsWith(q) ? 1 : 2;
    };
    for (const [items, limit] of [
        [resources, 10],
        [backup, 5],
        [software, 5],
        [logs, 6],
    ] as const)
        results.push(...items.toSorted((a, b) => rank(a) - rank(b)).slice(0, limit));

    for (const { kind, key, title, detail } of ready ? (search.data ?? []) : []) {
        if (!Object.hasOwn(records, kind)) continue;
        const [icon, label] = records[kind as keyof typeof records];
        results.push({
            key: kind + "-" + key,
            title: kind === "incident" ? incidentTitle(title) : title,
            icon,
            detail: [
                kind === "task" ? "Task #" + key : label,
                kind === "task" && Object.hasOwn(taskStates, detail)
                    ? taskStates[detail as keyof typeof taskStates].title
                    : resourceLabel(detail.replaceAll("_", " ")),
            ]
                .filter(Boolean)
                .join(" · "),
            open: () => {
                switch (kind) {
                    case "task": {
                        return void navigate({
                            to: "/tasks",
                            search: { task: Number(key) },
                        });
                    }
                    case "incident": {
                        return void navigate({
                            to: "/alerts",
                            search: {
                                incident: key,
                                view: detail === "resolved" ? "resolved" : "current",
                            },
                            hash: "incidents",
                        });
                    }
                    case "job": {
                        return void navigate({
                            to: "/jobs",
                            search: { run: key },
                            hash: "history",
                        });
                    }
                    case "report": {
                        return void navigate({
                            to: "/reports/$reportId",
                            params: { reportId: key },
                        });
                    }
                    case "chat": {
                        return void navigate({
                            to: "/mira/$conversationId",
                            params: { conversationId: key },
                        });
                    }
                }
            },
        });
    }
    results.sort((a, b) => rank(a) - rank(b));
    results.push({
        key: "ask",
        title: "Ask Mira",
        icon: Bot,
        detail: term,
        open: () =>
            void navigate(
                prepareQuestion(
                    client,
                    contextualRequest({ kind: "search", name: term }, "ask").description
                )
            ),
    });
    const queries = [
        ["Infrastructure", query],
        ["Applications", control.query],
        ["Backup jobs", jobs.query],
        ["PBS", catalog.query],
        ["Updates", updates],
        ["Logs", sources],
        ["Records", search],
    ] as const;
    const failed = queries.filter(([, item]) => item.isError).map(([label]) => label);
    return {
        results,
        failed,
        loading: !ready || queries.some(([, item]) => item.isLoading),
    };
}
