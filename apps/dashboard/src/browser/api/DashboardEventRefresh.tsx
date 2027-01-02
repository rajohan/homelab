import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import { queryRefresh } from "@homelab/ui";
import { type QueryKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";

import { useSoundEvent, useSounds } from "../features/notifications/sounds";
import { readEventPositions } from "./mcp";

type Positions = HttpContracts["eventPositions"]["output"];
type Stream = (typeof httpOperations.eventPositions.streams)[number];
const operations: Readonly<Partial<Record<string, Stream>>> = {
    jobs: "jobs",
    worker: "worker",
    schedules: "schedules",
    updates: "updates",
    alerts: "alerts",
    rules: "alerts",
    security: "alerts",
    infrastructure: "infrastructure",
    applications: "applications",
    backups: "backups",
    "backup-catalog": "backups",
    snapshots: "backups",
    releases: "releases",
    deployment: "releases",
};
const miraViews: Readonly<Partial<Record<string, Stream>>> = {
    automations: "automation",
    controls: "control",
    runs: "run",
    run: "run",
    code: "code",
    "improvement-grant": "improvement",
    code_jobs: "code_jobs",
    "code-checks": "code_jobs",
    tasks: "task",
    task: "task",
    "task-number": "task",
    "task-references": "task",
    "task-suggestions": "task",
    calendar: "calendar",
    "calendar-day": "calendar",
    "calendar-event": "calendar",
    reports: "report",
    report: "report",
    memory: "memory",
    knowledge: "knowledge",
    agents: "agent",
    files: "file",
    "chat-files": "file",
    "message-files": "file",
    "file-text": "file",
    conversation: "conversation",
    conversations: "conversation",
    proposals: "conversation",
    computers: "computer",
};

function stream(key: QueryKey) {
    if (key[0] !== "operations" || typeof key[1] !== "string") return;
    if (key[1] === "releases" && key[2] === "dependencies") return "updates";
    return key[1] === "mira" && typeof key[2] === "string"
        ? miraViews[key[2]]
        : operations[key[1]];
}

/** Refresh visible queries when another client commits a change to their underlying domain.
 * @returns No visual elements.
 */
export function DashboardEventRefresh() {
    const client = useQueryClient();
    const sounds = useSounds();
    const previous = useRef<Positions | undefined>(undefined);
    const { data } = useQuery({
        queryKey: ["event-positions"],
        queryFn: ({ signal }) => readEventPositions(signal),
        ...queryRefresh("fast"),
        refetchIntervalInBackground:
            sounds.enabled && (sounds.message || sounds.attention),
        gcTime: 0,
    });
    useSoundEvent("message", data?.reply);
    useSoundEvent("attention", data?.attention);
    useEffect(() => {
        if (!data) return;
        const before = previous.current;
        previous.current = data;
        if (!before) return;
        const changed = new Set(
            httpOperations.eventPositions.streams.filter(
                (name) => data[name] !== before[name]
            )
        );
        if (changed.has("maintenance")) changed.add("calendar");
        // The operator's library can also display personal memories.
        if (changed.has("memory")) changed.add("knowledge");
        // The automation list also displays each definition's current switch state.
        if (changed.has("presets") || changed.has("control")) changed.add("automation");
        // Deleting an agent also changes channel membership, leadership and
        // conversation grouping without a separate conversation event.
        if (changed.has("agent")) changed.add("conversation");
        if (changed.size > 0)
            void client.invalidateQueries(
                {
                    predicate: (query) => {
                        if (query.queryKey[0] === "notifications")
                            return changed.has("notifications") || changed.has("inbox");
                        const [root, domain, view] = query.queryKey;
                        if (
                            root === "operations" &&
                            domain === "mira" &&
                            view === "preview"
                        ) {
                            return (
                                changed.has("automation") ||
                                changed.has("run") ||
                                changed.has("agent") ||
                                changed.has("mail")
                            );
                        }
                        if (
                            root === "operations" &&
                            domain === "workspace" &&
                            view === "incident" &&
                            (changed.has("calendar") || changed.has("alerts"))
                        )
                            return true;
                        if (
                            root === "operations" &&
                            domain === "mira" &&
                            view === "calendar" &&
                            changed.has("alerts") &&
                            (
                                query.queryKey[3] as
                                    | { maintenanceOnly?: boolean }
                                    | undefined
                            )?.maintenanceOnly
                        )
                            return true;
                        const name = stream(query.queryKey);
                        return name !== undefined && changed.has(name);
                    },
                },
                { cancelRefetch: false }
            );
    }, [client, data]);
    return null;
}
