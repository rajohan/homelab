import { CompactFilePath, MarkdownText } from "@homelab/ui";
import { ChevronRight, type LucideIcon } from "lucide-react";
import { type ReactNode, useState } from "react";

/** Keep the latest event on one line and reveal its complete activity stream on request.
 * @returns An independently expandable work-note or tool section.
 */
export function ChatActivityDisclosure({
    label,
    icon: Icon,
    count,
    summary,
    summaryFormat = "text",
    onOpenChange,
    children,
}: {
    readonly label: string;
    readonly icon: LucideIcon;
    readonly count?: number | undefined;
    readonly summary: string;
    readonly summaryFormat?: "text" | "code" | "path";
    readonly onOpenChange?: ((open: boolean) => void) | undefined;
    readonly children: ReactNode;
}) {
    const [open, setOpen] = useState(false);
    return (
        <details
            open={open}
            onToggle={(event) => {
                setOpen(event.currentTarget.open);
                onOpenChange?.(event.currentTarget.open);
            }}
            className="group/activity min-w-0"
        >
            <summary
                title={open ? undefined : summary}
                className="flex min-h-11 cursor-pointer list-none items-center gap-2 px-2.5 py-1 text-xs hover:bg-primary-800/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 sm:min-h-8 pointer-coarse:min-h-11 [&::-webkit-details-marker]:hidden"
            >
                <Icon
                    size={14}
                    aria-hidden="true"
                    className="shrink-0 text-primary-400"
                />
                <span className="shrink-0 font-medium text-primary-100">{label}</span>
                {count !== undefined && (
                    <span className="shrink-0 text-primary-400 tabular-nums">
                        {count}
                    </span>
                )}
                <span className="min-w-0 flex-1 truncate text-primary-400 group-open/activity:invisible">
                    {summaryFormat === "path" && <CompactFilePath path={summary} />}
                    {summaryFormat === "code" && <code>{summary}</code>}
                    {/* Paragraphs and line breaks run on, so the preview stays one line. */}
                    {summaryFormat === "text" && (
                        <span className="[&_br]:hidden [&_span]:inline">
                            <MarkdownText>{summary}</MarkdownText>
                        </span>
                    )}
                </span>
                <ChevronRight
                    size={13}
                    aria-hidden="true"
                    className="shrink-0 text-primary-400 group-open/activity:rotate-90 motion-safe:transition-transform"
                />
            </summary>
            {open && children}
        </details>
    );
}
