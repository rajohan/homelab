import type { ManagedApplication } from "@homelab/contracts/applications";
import {
    DetailSection,
    LoadingState,
    ScrollList,
    SearchInput,
    Switch,
    TimeRangeSelect,
} from "@homelab/ui";
import { ScrollText } from "lucide-react";
import { useDeferredValue, useEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { LogReadError } from "../logs/LogReadError";
import { useLogFeed } from "../logs/useLogFeed";
import { ApplicationLogLine } from "./ApplicationLogLine";

const ranges = ["15m", "1h", "6h", "24h", "7d"] as const;

/**
 * Inspect a fixed application's Loki history with literal search and cursor continuation.
 * @returns A live first page; loading older records pauses refresh to preserve reading position.
 */
export function ApplicationLogs({
    application,
    anchor,
}: {
    readonly anchor: string;
    readonly application: ManagedApplication;
}) {
    const [range, setRange] = useState<(typeof ranges)[number]>("24h");
    const [search, setSearch] = useState("");
    const filter = useDeferredValue(search);
    const section = useRef<HTMLDivElement>(null);
    const [visible, setVisible] = useState(false);
    useEffect(() => {
        const element = section.current;
        if (!element) return;
        const observer = new IntersectionObserver(
            ([entry]) => setVisible(entry?.isIntersecting ?? false),
            {
                root: element.closest("section[tabindex]"),
                rootMargin: "80px",
            }
        );
        observer.observe(element);
        return () => observer.disconnect();
    }, []);
    const { rows, live, changeLive, pending, failure, continuation } = useLogFeed(
        visible,
        ["operations", "applications", "logs", application.id, range, filter],
        (cursor, signal) =>
            api.applications.logs.query(
                {
                    host: application.host,
                    container: application.containerId,
                    range,
                    search: filter,
                    ...(cursor ? { cursor } : {}),
                },
                { signal }
            )
    );
    return (
        <div ref={section}>
            <DetailSection
                anchor={anchor}
                icon={ScrollText}
                title="Application logs"
                actions={
                    <TimeRangeSelect ranges={ranges} value={range} onChange={setRange} />
                }
            >
                <SearchInput
                    label="Search logs"
                    clearLabel="Clear log search"
                    placeholder="Find text in logs…"
                    value={search}
                    onChange={(value) => setSearch(value.slice(0, 160))}
                />
                <Switch label="Live updates" checked={live} onChange={changeLive} />
                {pending && <LoadingState label="Loading logs…" />}
                {failure && <LogReadError {...failure} />}
                {!pending && !failure && rows.length === 0 && (
                    <p className="text-sm text-primary-400">
                        No matching entries in this time range. Try a wider range or clear
                        the search.
                    </p>
                )}
                {rows.length > 0 && (
                    <ScrollList
                        label="Application logs"
                        className="rounded-lg border border-primary-700 bg-primary-950"
                        itemClassName="border-b border-primary-700/70 pb-0"
                        rows={rows}
                        getKey={(entry) => entry.id}
                        renderItem={(entry) => <ApplicationLogLine entry={entry} />}
                        continuation={continuation}
                    />
                )}
            </DetailSection>
        </div>
    );
}
