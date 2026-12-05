import display from "./miraActivityDisplay.json";

const toolNames: Readonly<Record<string, string>> = display.labels;

/**
 * Name shared code tools without implying which execution target they use.
 * @param tool - Durable tool key, retained unchanged in receipts and approvals.
 * @returns The label shown for this recorded tool invocation.
 */
export function toolLabel(tool: string): string {
    return toolNames[tool] ?? tool.replace(/^mira_/, "").replaceAll("_", " ");
}
