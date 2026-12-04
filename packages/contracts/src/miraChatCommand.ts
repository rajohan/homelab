import display from "./miraActivityDisplay.json";

export { default as activityFields } from "./miraActivityDisplay.json";

/** Owner-visible evidence from an observed command in a manual chat. */
export interface MiraChatCommand {
    /** Absent on historical shell receipts. */
    kind?: "search" | "tool";
    text: string;
    target: string;
    exitCode: number | null;
    hasOutput: boolean;
    truncated: boolean;
    withheld: boolean;
}

/** Retained, bounded streams and any combined or harness log. */
export interface MiraChatCommandOutput {
    stdout: string;
    stderr: string;
    log: string;
}

const toolNames: Readonly<Record<string, string>> = display.labels;

/**
 * Name shared code tools without implying which execution target they use.
 * @param tool - Durable tool key, retained unchanged in receipts and approvals.
 * @returns A display label independent of Main or Daytona selection.
 */
export function toolLabel(tool: string): string {
    return toolNames[tool] ?? tool.replace(/^mira_/, "").replaceAll("_", " ");
}
