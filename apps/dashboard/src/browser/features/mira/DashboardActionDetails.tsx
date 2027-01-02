import type { MiraProposal } from "@homelab/contracts/mira";
import { ChevronDown } from "lucide-react";

function fields(value: unknown): Record<string, unknown> | undefined {
    if (value && typeof value === "object" && !Array.isArray(value))
        return Object.fromEntries(Object.entries(value));
    return undefined;
}

const labels: Record<string, string> = {
    requestId: "Request ID",
    target: "Target",
    id: "ID",
    prerelease: "Pre-release",
    includeTools: "Include host tools",
    revision: "Revision",
    operation: "Operation",
    allowDigest: "Allow digest changes",
};

function label(key: string): string {
    const words = key.replaceAll(/([a-z])([A-Z])/g, "$1 $2").toLowerCase();
    return labels[key] ?? words.charAt(0).toUpperCase() + words.slice(1);
}

/** Show the verified destination and all submitted arguments within the visible
 * review area used by the call controls.
 * @param props - Server-authored review and the chat formatter for exact values.
 * @returns A responsive list of the action's fields, including revisions.
 */
export function DashboardActionDetails({
    input,
    format,
}: {
    readonly input: MiraProposal["input"];
    readonly format: (value: unknown) => string;
}) {
    const request = fields(input.arguments);
    const args = fields(request?.arguments);
    const target = fields(input.target);
    const entries: [string, unknown][] = [];
    const identifiers: [string, unknown][] = [["operation", request?.action]];
    for (const [key, value] of Object.entries(target ?? {})) {
        if (key === "tools") {
            if (value !== null && value !== undefined)
                entries.push(...Object.entries(fields(value) ?? { tools: value }));
        } else if (key !== "version" || value !== args?.prerelease) {
            entries.push([key, value]);
        }
    }
    if (input.impact) entries.push(["impact", input.impact]);
    for (const [key, value] of Object.entries(args ?? {})) {
        // Only opaque correlation IDs and plan digests are secondary. A
        // target, an action and every editable parameter stay in view.
        if (
            typeof value === "string" &&
            ((key === "requestId" && /^[0-9a-f-]{36}$/i.test(value)) ||
                (key === "revision" && /^[0-9a-f]{64}$/i.test(value)))
        ) {
            identifiers.push([key, value]);
        } else if (key !== "includeTools" || value !== true || !fields(target?.tools)) {
            entries.push([key, value]);
        }
    }
    function valueText(value: unknown): string {
        if (typeof value === "boolean") return value ? "Yes" : "No";
        const exact = format(value);
        return typeof value === "string" && value && value.trim() === value
            ? exact.slice(1, -1)
            : exact;
    }
    return (
        <div
            data-call-review
            className="divide-y divide-white/10 rounded-xl border border-primary-700 bg-surface-card"
        >
            <dl className="divide-y divide-white/10">
                {entries.map(([key, value], index) => {
                    const names =
                        (key === "hosts" || key === "programs") &&
                        Array.isArray(value) &&
                        value.length > 0 &&
                        value.every(
                            (item) => typeof item === "string" && !item.includes(",")
                        );
                    return (
                        <div
                            key={key + index}
                            className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1 px-3 py-2"
                        >
                            <dt className="text-xs text-primary-400">{label(key)}</dt>
                            <dd className="min-w-0 text-sm wrap-anywhere whitespace-pre-wrap text-primary-100">
                                <bdi>
                                    {names
                                        ? value.map((item) => valueText(item)).join(", ")
                                        : valueText(value)}
                                </bdi>
                            </dd>
                        </div>
                    );
                })}
            </dl>
            <details className="group/details">
                <summary className="flex min-h-10 cursor-pointer list-none items-center justify-between gap-2 rounded-lg px-3 text-xs font-medium text-primary-200 hover:bg-white/5 focus-visible:outline-2 focus-visible:outline-accent-300 [&::-webkit-details-marker]:hidden">
                    Details
                    <ChevronDown
                        size={16}
                        aria-hidden="true"
                        className="group-open/details:rotate-180"
                    />
                </summary>
                <dl className="grid gap-2 px-3 pb-3">
                    {identifiers.map(([key, value]) => (
                        <div key={key} className="grid min-w-0 gap-1 text-xs">
                            <dt className="text-primary-400">{label(key)}</dt>
                            <dd className="font-mono wrap-anywhere text-primary-200">
                                <bdi>{valueText(value)}</bdi>
                            </dd>
                        </div>
                    ))}
                </dl>
            </details>
        </div>
    );
}
