import type { MiraReviewReference } from "@homelab/contracts/mira";
import { IconButton } from "@homelab/ui";
import { ChevronDown, GitFork, X } from "lucide-react";

/** Show the public review attached to a follow-up without putting its contents in the editor.
 * @param props - The original findings, optional draft controls and any stale-reference warning.
 * @returns A compact, expandable quote with removal only on unsent messages.
 */
export function ReviewReference({
    reference,
    warning,
    onRemove,
    disabled = false,
}: {
    readonly reference: MiraReviewReference;
    readonly warning?: string | undefined;
    readonly onRemove?: (() => void) | undefined;
    readonly disabled?: boolean;
}) {
    return (
        <div
            className="mb-1 flex min-w-0 items-start gap-1 rounded-lg border-l-2 border-accent-400 bg-accent-400/8 ps-1 text-xs text-primary-200"
            data-review-reference={reference.id}
        >
            <div className="min-w-0 flex-1">
                <details className="group/quote">
                    <summary className="flex min-h-10 cursor-pointer list-none items-center gap-2 rounded-md px-1.5 text-left hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 [&::-webkit-details-marker]:hidden">
                        <GitFork
                            size={14}
                            className="shrink-0 rotate-90 text-accent-300"
                            aria-hidden
                        />
                        <span className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2 gap-y-0.5 py-1.5 wrap-anywhere">
                            <span className="font-medium text-accent-300">
                                {reference.name}
                            </span>
                            <span>
                                {reference.agent} · Round {reference.round}
                            </span>
                        </span>
                        <ChevronDown
                            aria-hidden
                            size={14}
                            className="shrink-0 group-open/quote:rotate-180 motion-safe:transition-transform"
                        />
                    </summary>
                    <div className="space-y-1.5 px-2 pt-1 pb-2 text-xs leading-5 wrap-anywhere">
                        {reference.message && <p>{reference.message}</p>}
                        {reference.findings.length > 0 && (
                            <ul className="list-disc space-y-1 ps-4">
                                {reference.findings.map((finding, i) => (
                                    <li key={i}>{finding}</li>
                                ))}
                            </ul>
                        )}
                    </div>
                </details>
                {warning && (
                    <output className="block px-2 pb-2 leading-5 wrap-anywhere text-amber-300">
                        {warning}
                    </output>
                )}
            </div>
            {onRemove && (
                <IconButton
                    icon={X}
                    label="Remove review reference"
                    size="sm"
                    onClick={onRemove}
                    disabled={disabled}
                />
            )}
        </div>
    );
}
