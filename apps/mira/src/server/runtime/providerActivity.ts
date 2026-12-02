import * as v from "valibot";

import {
    chatCommandRecord,
    chatToolRecord,
    type CommandRecord,
} from "../data/chatCommands";

const itemId = v.pipe(v.string(), v.nonEmpty(), v.maxLength(256));
const searchSchema = v.object({
    type: v.literal("webSearch"),
    id: itemId,
    query: v.string(),
    action: v.nullish(
        v.object({
            type: v.string(),
            query: v.nullish(v.string()),
            queries: v.nullish(v.array(v.string())),
            url: v.nullish(v.string()),
            pattern: v.nullish(v.string()),
        })
    ),
    results: v.nullish(v.array(v.unknown())),
});
const commandSchema = v.object({
    type: v.literal("commandExecution"),
    id: itemId,
    command: v.string(),
    status: v.picklist(["completed", "failed", "declined"]),
    exitCode: v.nullable(v.pipe(v.number(), v.integer())),
    aggregatedOutput: v.nullable(v.string()),
});
const fileChangeSchema = v.object({
    type: v.literal("fileChange"),
    id: itemId,
    status: v.picklist(["completed", "failed", "declined"]),
    changes: v.array(
        v.object({
            path: v.string(),
            kind: v.object({
                type: v.picklist(["add", "update", "delete"]),
                movePath: v.nullish(v.string()),
            }),
            diff: v.string(),
        })
    ),
});

export interface ProviderActivity {
    agentThreadId?: string;
    id: string;
    tool: "web_search" | "command_execution" | "apply_patch";
    state: "succeeded" | "failed" | "rejected";
    record: CommandRecord;
}

function workspacePath(path: string) {
    return path.replace(/^\/workspace\/repo\//u, "");
}

function fileChangeActivity(
    item: v.InferOutput<typeof fileChangeSchema>
): ProviderActivity {
    const changes = item.changes.slice(0, 16).map(({ path, kind, diff }) => {
        const title = kind.movePath
            ? `${workspacePath(path)} → ${workspacePath(kind.movePath)}`
            : workspacePath(path);
        const record = chatCommandRecord("Main workspace", `${kind.type} ${title}`, {
            exitCode: null,
            log: diff,
        });
        return { ...record, title: record.withheld ? "Sensitive file" : title };
    });
    const title =
        changes.length === 1 ? changes[0]!.title : `${item.changes.length} file changes`;
    return {
        id: item.id,
        tool: "apply_patch",
        state: (
            { declined: "rejected", completed: "succeeded", failed: "failed" } as const
        )[item.status],
        record: chatToolRecord(
            "tool",
            title,
            "Main workspace",
            changes
                .map((change) =>
                    change.withheld
                        ? "Sensitive file content withheld."
                        : `${change.text}\n${change.log}`
                )
                .join("\n\n"),
            item.changes.length > changes.length ||
                changes.some((change) => change.truncated)
        ),
    };
}

function publicUrl(raw: string | undefined | null) {
    if (!raw || raw.length > 4096) return "";
    const url = URL.parse(raw);
    if (
        !url ||
        !["https:", "http:"].includes(url.protocol) ||
        url.username ||
        url.password
    )
        return "";
    return url.origin + url.pathname;
}

// Result objects are opaque in the native protocol. Retain only recognizable source
// titles and URLs. A new result type can never introduce raw provider output here.
function searchResults(results: readonly unknown[]) {
    const sources = new Map<string, string>();
    const entry = v.object({ title: v.nullish(v.string()), url: v.string() });
    const group = v.object({
        entries: v.optional(v.array(v.unknown())),
        results: v.optional(v.array(v.unknown())),
    });
    let truncated = results.length > 20;
    for (const result of results.slice(0, 20)) {
        const grouped = v.safeParse(group, result);
        const entries = (grouped.success &&
            (grouped.output.entries ?? grouped.output.results)) || [result];
        truncated ||= entries.length > 20;
        for (const child of entries.slice(0, 20)) {
            const parsed = v.safeParse(entry, child);
            if (!parsed.success) continue;
            const url = publicUrl(parsed.output.url);
            if (!url || sources.has(url)) continue;
            if (sources.size >= 12) {
                truncated = true;
                continue;
            }
            sources.set(
                url,
                [parsed.output.title?.slice(0, 300), url].filter(Boolean).join("\n")
            );
        }
    }
    const text = [...sources.values()].join("\n\n");
    return { text, truncated };
}

/** Project a completed provider item into owner-visible evidence. Dynamic tools keep their own receipts.
 * @param raw - One thread- and turn-scoped item from the pinned app-server.
 * @returns A bounded search, command transcript or file change when the provider supplied one.
 */
export function completedProviderActivity(raw: unknown): ProviderActivity | null {
    const parsed = v.safeParse(
        v.variant("type", [searchSchema, commandSchema, fileChangeSchema]),
        raw
    );
    if (!parsed.success) return null;
    const item = parsed.output;
    if (item.type === "fileChange") return fileChangeActivity(item);
    if (item.type === "commandExecution") {
        const failure =
            item.status === "failed" || (item.exitCode !== null && item.exitCode !== 0);
        const outcome = failure ? "failed" : "succeeded";
        return {
            id: item.id,
            tool: "command_execution",
            state: item.status === "declined" ? "rejected" : outcome,
            record: chatCommandRecord("Codex", item.command, {
                exitCode: item.exitCode,
                log: item.aggregatedOutput ?? "",
            }),
        };
    }
    const action = item.action;
    const url = publicUrl(action?.url);
    const queries = action?.queries?.length
        ? action.queries
        : [action?.query || item.query];
    let title = queries[0] || "Web search";
    const details: string[] = [];
    if (action?.type === "openPage" || action?.type === "findInPage") {
        title =
            action.type === "findInPage"
                ? `Find: ${action.pattern || item.query}`
                : "Open web page";
        if (url) details.push(url);
    } else if (queries.length > 1)
        details.push(
            queries
                .slice(0, 12)
                .map((query) => query.slice(0, 512))
                .join("\n")
        );
    const sources = searchResults(item.results ?? []);
    if (sources.text) details.push(sources.text);
    else if (item.results?.length)
        details.push(
            `${item.results.length} result records returned without displayable source links.`
        );
    return {
        id: item.id,
        tool: "web_search",
        state: "succeeded",
        record: chatToolRecord(
            "search",
            title,
            "Web search",
            details.join("\n\n"),
            queries.length > 12 || sources.truncated
        ),
    };
}
