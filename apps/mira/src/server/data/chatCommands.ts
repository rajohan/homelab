import type {
    MiraChatCommand,
    MiraChatCommandOutput,
} from "@homelab/contracts/miraChatCommand";

import type { MiraQuery } from "./context";

export type CommandRecord = MiraChatCommand & MiraChatCommandOutput;
interface CommandResult extends Partial<MiraChatCommandOutput> {
    exitCode: number | null;
    truncated?: boolean;
}

// Retire the entire sensitive stream. Substituting one matching token could leave the same value elsewhere.
const privateCommand = [
    /\b(?:printenv|setenv|keyring|keychain|sshpass|credential(?:s|-store|-cache)?|credentials?|password|passwd|secret(?:s)?|token|authorization|private[_-]?key|api[_-]?key|access[_-]?key|client[_-]?secret)\b/iu,
    /(?:^|[\s;&|(])(?:env|declare\s+-[px]+|set|export(?:\s+-p)?)\s*(?:$|[|;&>])/iu,
    /(?:\bdocker\s+(?:container\s+)?inspect\b|\bkubectl\s+(?:get|describe)\s+secret\b|\b(?:pass\s+show|security\s+find-\S+-password)\b)/iu,
    /(?:^|[/\s"'=])\.(?:env(?:[.\s/"']|$)|npmrc\b|netrc\b|pgpass\b|ssh\/|aws\/credentials\b|docker\/config\.json)/iu,
    /(?:[/\s"']id_(?:rsa|ed25519|ecdsa)\b|\/proc\/[^\s/]+\/environ\b|\/(?:run|var\/run)\/secrets\/|\b(?:process\.env|os\.environ|os\.getenv)\b)/iu,
    /\$[{(\w-]*(?:token|password|secret|private_key|api_key)\b|\b(?:curl|wget)\b[^\n]*(?:--user(?:=|\s)|\s-u(?:\s|['"]))/iu,
];
const privateValue = [
    /-----BEGIN (?:[A-Z ]*PRIVATE KEY|PGP PRIVATE KEY BLOCK)-----/iu,
    /\b(?:authorization|proxy-authorization|set-cookie|cookie)\s*:|\b(?:basic|bearer)\s+[\w.+/=-]{6,}/iu,
    /\b(?:gh[pousr]_|github_pat_|sk-(?:proj-|svcacct-)?|xox[baprs]-|dp\.(?:st|ct|sa|pt)\.)[\w.-]{8,}|\b(?:AKIA|ASIA)[A-Z\d]{16}\b|\beyJ[\w-]+\.[\w-]+\.[\w-]+/u,
    /\b[a-z][a-z\d+.-]{0,24}:\/\/[^/\s:@]+:[^/\s@]+@|\bdata:[^,\s]{0,150};base64,/iu,
    /(?:^|[^\w.-])[\w.-]{0,128}(?:password|passwd|token|secret|api[_-]?key|private[_-]?key|access[_-]?key|session[_-]?(?:id|key))[\w.-]{0,64}["']?\s*[:=]\s*\S/iu,
];

function containsCredential(value: string) {
    return privateValue.some((pattern) => pattern.test(value));
}

function displayText(value: string) {
    return Bun.stripANSI(value)
        .replaceAll(/\r\n?/gu, "\n")
        .replaceAll(/[\p{Cc}\p{Cf}]/gu, (char) =>
            char === "\n" || char === "\t" ? char : ""
        )
        .toWellFormed();
}

/** Prepare a compact, passive tool transcript without storing arbitrary arguments or response bodies.
 * @param kind - Presentation category for the observed operation.
 * @param title - Operator-visible search or resource being inspected.
 * @param target - Static display label for its source.
 * @param output - Explicitly selected public result fields.
 * @param truncated - Whether the producer omitted results.
 * @returns A size-limited record usable by the existing owner-scoped Activity reader.
 */
export function chatToolRecord(
    kind: "search" | "tool",
    title: string,
    target: string,
    output: string,
    truncated = false
): CommandRecord {
    const text = displayText(title);
    const log = displayText(output);
    const withheld = containsCredential(text) || containsCredential(log);
    return {
        kind,
        text: withheld ? "Sensitive operation" : text.slice(0, 512).toWellFormed(),
        target,
        exitCode: null,
        hasOutput: !withheld && !!log,
        withheld,
        truncated: truncated || text.length > 512 || log.length > 4096,
        log: withheld ? "" : log.slice(0, 4096).toWellFormed(),
        stdout: "",
        stderr: "",
    };
}

/** Prepare passive display data before persistence. No unfiltered command or stream enters the receipt.
 * @param target - Provisioned target identifier or a service-defined code executor.
 * @param command - The observed shell text or fixed process argv.
 * @param result - Confirmed exit and streams supplied by the execution transport.
 * @returns A bounded transcript, with credential-bearing material suppressed.
 */
export function chatCommandRecord(
    target: string,
    command: string,
    result: CommandResult
): CommandRecord {
    const text = displayText(command);
    // Inspect beyond the retained prefix so a boundary cannot split a credential signature.
    const inspected = (value: string | undefined) =>
        displayText(value?.slice(0, 8192) ?? "");
    const stdout = inspected(result.stdout),
        stderr = inspected(result.stderr),
        log = inspected(result.log);
    const hideCommand =
        privateCommand.some((pattern) => pattern.test(text)) || containsCredential(text);
    const withheld =
        hideCommand || [stdout, stderr, log].some((value) => containsCredential(value));
    const truncated =
        Boolean(result.truncated) ||
        text.length > 2048 ||
        [result.stdout, result.stderr, result.log].some(
            (value) => (value?.length ?? 0) > 4096
        );
    const safe = (value: string) => (withheld ? "" : value.slice(0, 4096).toWellFormed());
    return {
        text: hideCommand ? "Sensitive command" : text.slice(0, 2048).toWellFormed(),
        target,
        exitCode: result.exitCode,
        hasOutput: !withheld && Boolean(stdout || stderr || log),
        withheld,
        truncated,
        stdout: safe(stdout),
        stderr: safe(stderr),
        log: safe(log),
    };
}

/** Link the observed dispatcher result to its exact manual chat proposal and immutable reviewed job content.
 * @param query - Same transaction as the job's observed completion.
 * @param job - Durable code-job identity and owning operator.
 * @param record - Redacted, bounded execution evidence.
 */
export async function recordCodeJobCommand(
    query: MiraQuery,
    job: { id: string; owner: string },
    record: CommandRecord
) {
    await query`UPDATE mira_tool_receipts t SET command_record=${JSON.stringify(record)}::text::jsonb
        FROM mira_daytona_jobs j JOIN mira_runs r ON r.owner=j.owner AND r.conversation_id=j.conversation_id
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
        WHERE j.id=${job.id} AND j.owner=${job.owner} AND j.content_hash<>'' AND r.manual AND r.automation_id IS NULL AND t.run_id=r.id
        AND t.id=j.source_receipt_id AND t.tool IN ('mira_code_run','mira_code_check','mira_code_edit','mira_code_read_sources')`;
}
