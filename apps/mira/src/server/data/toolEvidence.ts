import { toolLabel } from "@homelab/contracts/miraChatCommand";

import { chatToolRecord } from "./chatCommands";

// Select metadata at known boundaries. In particular never walk an arbitrary response,
// dashboard payload, page outline, file body, email, keystroke stream or screenshot.
const requestFields = (
    "action operation mode requestMode profile target inspect view path file checkout prefix search query " +
    "title subject name slug dependency version number taskId id messageId checkId tabId " +
    "start end startsAt endsAt timeZone dueAt status assignee priority archived due kind " +
    "commit branch offset waitSeconds x y toX toY deltaX deltaY button direction postId community sort"
).split(" ");
const resultFields = (
    "state status effect approvalRequired configured deleted changed enabled required available " +
    "placement mode scope executionTarget operation role kind id number title subject name label " +
    "path slug branch commit version dependency sha256 taskId jobId runId requestId messageId " +
    "host service unit task priority assignee dueAt startsAt endsAt timeZone operatorReminderAt " +
    "miraReminderAt capturedAt observedAt lastSuccessAt bytes mediaType width height " +
    "additions deletions exitCode count total queued applied stale rebootRequired " +
    "author community claimed karma posts comments current enabledAt until attemptsPerDay"
).split(" ");
const collections = (
    "rows items matches results entries events files paths attachments messages recentlyClosed " +
    "incidents jobs snapshots services reads actions operatorOnly sites manifest posts comments " +
    "submissions publications deliveries questions context"
).split(" ");
const pageMarkers = [
    "next",
    "nextCursor",
    "nextBeforeMessageId",
    "nextOffset",
    "nextAfter",
    "nextPage",
    "truncated",
    "moreAvailable",
    "manifestTruncated",
];
const countedInputs = ["to", "cc", "bcc", "attachmentIds", "questions", "paths", "files"];

function object(value: unknown): Record<string, unknown> {
    return value !== null && typeof value === "object" && !Array.isArray(value)
        ? (value as Record<string, unknown>)
        : {};
}

function label(key: string) {
    return key
        .replaceAll(/([a-z])([A-Z])/gu, "$1 $2")
        .replaceAll("_", " ")
        .replace(/^./u, (c) => c.toUpperCase());
}

function valueText(value: unknown) {
    if (typeof value === "boolean") return value ? "Yes" : "No";
    if (typeof value === "number" && Number.isFinite(value)) return String(value);
    if (typeof value !== "string" || !value.trim()) return "";
    if (value.length > 512) return `[${value.length} characters omitted]`;
    // Do not retain a tempting prefix of an opaque encoded payload.
    if (/^[a-z\d+/=_-]{96,}$/iu.test(value) || /^data:/iu.test(value)) return "";
    return value.replaceAll(/\s+/gu, " ").trim();
}

function site(value: unknown) {
    const url =
        typeof value === "string" && value.length <= 4096 ? URL.parse(value) : null;
    return url && ["http:", "https:"].includes(url.protocol) ? url.origin : "";
}

function fieldLines(data: Record<string, unknown>, keys: readonly string[]) {
    return keys.flatMap((key) => {
        const value = valueText(data[key]);
        return value ? [`${label(key)}: ${value}`] : [];
    });
}

function rowCaption(value: unknown, tool: string) {
    const row = object(value);
    const number = typeof row.number === "number" ? `#${row.number}` : "";
    const name =
        row.title ||
        row.subject ||
        row.name ||
        row.path ||
        row.label ||
        row.slug ||
        row.automationTitle ||
        (tool === "mira_controls_list" ? row.key : undefined) ||
        row.host ||
        row.unit ||
        row.messageId ||
        row.id;
    const enabled = row.enabled === true ? "enabled" : "paused";
    const status =
        row.state ??
        row.status ??
        (typeof row.enabled === "boolean" ? enabled : undefined);
    return [number, valueText(name), valueText(status)].filter(Boolean).join(" · ");
}

function describe(tool: string, result: unknown) {
    const lines: string[] = [];
    let truncated = false;
    function list(key: string, values: unknown[]) {
        const names = values
            .slice(0, 8)
            .map((value: unknown) =>
                typeof value === "string" &&
                ["paths", "files", "operatorOnly"].includes(key)
                    ? valueText(value)
                    : rowCaption(value, tool)
            );
        lines.push(
            `${label(key)}: ${values.length}`,
            ...names.filter(Boolean).map((s) => `  ${s}`)
        );
        truncated ||= values.length > 8;
    }
    function metadata(value: unknown) {
        const data = object(value);
        lines.push(...fieldLines(data, resultFields));
        if (site(data.url)) lines.push(`Website: ${site(data.url)}`);
        for (const key of collections) {
            const values = data[key];
            if (Array.isArray(values)) list(key, values);
        }
        truncated ||= pageMarkers.some((key) => Boolean(data[key]));
    }
    if (Array.isArray(result)) list("results", result);
    else if (result === null) lines.push("No matching result.");
    else if (result === undefined)
        lines.push(
            tool === "mira_calendar_delete"
                ? "Calendar event deleted."
                : "Completed without a return value."
        );
    else {
        const root = object(result);
        metadata(root);
        if (tool === "mira_skill_update_plan" && Array.isArray(root.releases))
            for (const release of root.releases) {
                const data = object(release);
                lines.push(
                    ...fieldLines(data, [
                        "skill",
                        "tag",
                        "revision",
                        "contentHash",
                        "files",
                    ])
                );
            }
        for (const key of [
            "file",
            "change",
            "grant",
            "attempt",
            "hosts",
            "backups",
            "hostRestartChecks",
            "installedHomelabContainers",
        ]) {
            if (!(key in root)) continue;
            lines.push(`${label(key)}:${root[key] === null ? " None" : ""}`);
            if (root[key] !== null) metadata(root[key]);
        }
        if (tool.startsWith("mira_herenow_") || tool.startsWith("mira_moltbook_"))
            metadata(root.data);
        if (tool === "mira_dashboard_read" && "data" in root) {
            const value = root.data;
            if (value === null) lines.push("No matching value.");
            else if (typeof value === "number" || typeof value === "boolean")
                lines.push(`Value: ${valueText(value)}`);
            else if (typeof value === "string")
                lines.push(`Text returned: ${value.length} characters`);
            else
                lines.push(
                    `Dashboard record: ${Object.keys(object(value)).length} fields`
                );
        }
        if (tool === "mira_dashboard_read" && typeof root.text === "string")
            lines.push(`Text returned: ${root.text.length} characters`);
        if (tool === "mira_workspace_read" && root.content === null)
            lines.push("File content unavailable.");
        if (Array.isArray(root.elements))
            lines.push(`Screen elements: ${root.elements.length}`);
        if (Array.isArray(root.refs)) lines.push(`Page elements: ${root.refs.length}`);
        const tabs = object(root.tabs);
        if (Array.isArray(tabs.items)) {
            lines.push(`Tabs: ${tabs.items.length}`);
            for (const tab of tabs.items.slice(0, 8)) {
                const item = object(tab);
                lines.push(
                    `  ${site(item.url) || "Browser page"}${item.id === tabs.selectedId ? " (selected)" : ""}`
                );
            }
        }
        if (lines.length === 0) {
            if (tool === "mira_attachment_read" && typeof root.message === "string")
                lines.push("Image attachment; no text was returned.");
            else if (typeof result === "number" || typeof result === "boolean")
                lines.push(valueText(result));
            else lines.push("The tool returned no displayable metadata.");
        }
    }
    return { lines, truncated };
}

function requestEvidence(tool: string, input: unknown) {
    const args = object(input);
    const request = fieldLines(args, requestFields);
    if (
        tool === "mira_browser_input" &&
        typeof args.ref === "string" &&
        /^p\d{1,16}:\d{1,6}$/u.test(args.ref)
    )
        request.push(`Page element: ${args.ref}`);
    if (site(args.url)) request.push(`Website: ${site(args.url)}`);
    if (typeof args.text === "string")
        request.push(`Text: ${args.text.length} characters`);
    for (const key of countedInputs) {
        if (Array.isArray(args[key])) request.push(`${label(key)}: ${args[key].length}`);
    }
    if (tool === "mira_dashboard_request")
        request.push(...fieldLines(object(args.arguments), requestFields));
    const resource =
        valueText(
            args.title ||
                args.subject ||
                args.action ||
                args.path ||
                args.search ||
                args.query ||
                args.name ||
                args.view ||
                args.target ||
                args.start
        ) || site(args.url);
    return { action: toolLabel(tool), resource, request };
}

/** Keep a proposal inspectable while its live receipt supplies the current operator decision.
 * @param tool - Registered tool that issued the request.
 * @param input - Exact proposed fields or questions; answers and content bodies are omitted.
 * @returns Passive request details valid even after approval, rejection or expiry.
 */
export function requestedToolActivity(tool: string, input: unknown) {
    const { action, resource, request } = requestEvidence(tool, input);
    return chatToolRecord(
        "tool",
        [action, resource].filter(Boolean).join(" · "),
        "",
        request.join("\n")
    );
}

/** Reduce actual arguments and the observed result to bounded operator-visible evidence.
 * @param tool - Service-owned tool identifier.
 * @param input - Request arguments. Text typed into another app is never retained.
 * @param result - Actual domain result, or a terminal failure supplied by the receipt owner.
 * @returns Sanitized display data only; structured observations retain no pixels or control tokens.
 */
export function toolEvidence(tool: string, input: unknown, result: unknown) {
    const { action, resource, request } = requestEvidence(tool, input);
    let observed = result;
    if (
        ["mira_computer_observe", "mira_browser_observe", "mira_browser_tabs"].includes(
            tool
        )
    ) {
        const content = object(result).content;
        const first = Array.isArray(content) ? object(content[0]) : {};
        // Only the tool's own first JSON envelope is metadata. All later content belongs to the page.
        if (first.type === "text" && typeof first.text === "string") {
            try {
                observed = object(JSON.parse(first.text)).result;
            } catch {
                observed = {};
            }
        }
    }
    const { lines, truncated } = describe(tool, observed);
    const row = object(observed);
    const reference =
        typeof row.number === "number"
            ? [`#${row.number}`, valueText(row.title)].join(" ").trim()
            : valueText(row.title);
    return chatToolRecord(
        "tool",
        [action, resource || reference].filter(Boolean).join(" · "),
        "",
        [
            ...(request.length > 0 ? ["Request", ...request, ""] : []),
            "Result",
            ...lines,
        ].join("\n"),
        truncated
    );
}
