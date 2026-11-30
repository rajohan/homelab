import { chatToolRecord } from "./chatCommands";
import { toolEvidence } from "./toolEvidence";

function fields(value: unknown): Record<string, unknown> {
    return value !== null && typeof value === "object" && !Array.isArray(value)
        ? (value as Record<string, unknown>)
        : {};
}

function text(value: unknown) {
    return typeof value === "string" ? value.slice(0, 512) : "";
}
const detail = (title: string, target: string, log: string, truncated = false) =>
    chatToolRecord("tool", title, target, log, truncated);

/** Select useful evidence from Homelab tools whose output is not a shell transcript.
 * @param tool - Registered tool that actually ran.
 * @param input - Validated by that tool before successful completion.
 * @param result - Observed return value. File bodies, dashboard payloads and images stay out of receipts.
 * @returns Passive display details, or null to keep the ordinary compact Activity row.
 */
function specificActivity(tool: string, input: unknown, result: unknown) {
    const args = fields(input),
        envelope = fields(result),
        out =
            tool.startsWith("mira_github_") &&
            envelope.trust === "untrusted_repository_content"
                ? fields(envelope.data)
                : envelope;
    if (
        tool === "mira_github_tree" ||
        tool === "mira_github_work" ||
        tool === "mira_github_pull_request"
    ) {
        const rows: unknown = out.rows ?? out.files;
        if (!Array.isArray(rows)) return null;
        const lines = rows
            .slice(0, 24)
            .map((entry: unknown) => {
                const row = fields(entry);
                return typeof row.number === "number"
                    ? `#${row.number} ${text(row.title)}`
                    : text(row.path);
            })
            .filter(Boolean);
        const title = {
            mira_github_tree: text(args.prefix) || "Repository tree",
            mira_github_work: "Open pull requests",
            mira_github_pull_request: `Pull request #${Number(args.number)}`,
        }[tool];
        return detail(
            title,
            "GitHub",
            [`${rows.length} returned`, ...lines].join("\n"),
            rows.length > 24 || !!out.nextAfter || !!out.nextPage
        );
    }
    if (
        tool === "mira_github_file" ||
        tool === "mira_workspace_read" ||
        tool === "mira_skill_read"
    ) {
        const name =
            text(out.path) || text(args.path) || text(args.file) || text(args.id);
        if (!name) return null;
        const body = out.content ?? out.text;
        const chars = typeof body === "string" ? `${body.length} characters read` : "";
        const info = [
            text(out.status),
            typeof out.bytes === "number" ? `${out.bytes} bytes` : chars,
        ];
        return detail(
            name,
            {
                mira_github_file: "GitHub",
                mira_skill_read: "Skill",
                mira_workspace_read: "Workspace",
            }[tool],
            info.filter(Boolean).join(" · ")
        );
    }
    if (tool === "mira_file_create" || tool === "mira_attachment_read") {
        const file = fields(out.file);
        if (tool === "mira_file_create")
            return detail(
                text(file.name) || text(args.name),
                "File created",
                typeof file.bytes === "number" ? `${file.bytes} bytes` : ""
            );
        if (typeof out.text === "string")
            return detail(
                text(out.name) || "Read attachment",
                "Chat file",
                `${out.text.length} characters read`,
                typeof out.nextOffset === "number" || out.extractionTruncated === true
            );
    }
    if (tool === "mira_code_result") {
        const files: unknown[] = Array.isArray(out.files) ? out.files : [];
        return detail(
            "Code result",
            text(out.executionTarget),
            [
                text(out.state),
                typeof out.exitCode === "number" ? `Exit ${out.exitCode}` : "",
                ...files.slice(0, 24).map((file) => text(fields(file).name)),
            ]
                .filter(Boolean)
                .join("\n"),
            files.length > 24
        );
    }
    if (tool === "mira_dashboard_read") {
        const names = Array.isArray(out.fields)
            ? out.fields
                  .slice(0, 32)
                  .map((name: unknown) => text(name))
                  .join(", ")
            : "";
        return detail(
            text(args.view),
            "Dashboard",
            Array.isArray(out.items)
                ? `${out.items.length} of ${Number(out.total)} items returned`
                : names,
            typeof out.nextOffset === "number"
        );
    }
    return null;
}

/** Summarize a completed manual tool call, preserving specialized search and file evidence.
 * @param tool - Registered action name.
 * @param input - Actual arguments supplied by the caller.
 * @param result - Observed return value of the tool.
 * @returns A bounded tool record for the authenticated Activity view.
 */
export function completedToolActivity(tool: string, input: unknown, result: unknown) {
    const record = specificActivity(tool, input, result);
    return record && (record.hasOutput || record.withheld)
        ? record
        : toolEvidence(tool, input, result);
}
