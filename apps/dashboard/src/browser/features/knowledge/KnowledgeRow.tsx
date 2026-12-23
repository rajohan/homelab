import { Badge, BreakableName, formatDateTimeParts, OpenArrow } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Link2, LockKeyhole, UserRound } from "lucide-react";

import { KnowledgeIcon } from "./KnowledgeIcon";
import { type Entry, kinds, type Review, state, symbol } from "./library";

/** Show the same link and context in recent, search and review lists.
 * @param props - Record, current selection and the optional reason for this match.
 * @returns A full-width page link whose metadata does not push actions below long titles.
 */
export function KnowledgeRow({
    entry,
    selected,
    reason,
    excerpt,
    line,
    history = false,
    archived = false,
    prefix,
}: {
    readonly entry: Entry;
    readonly prefix: string;
    readonly selected?: string | undefined;
    readonly reason?: Review | undefined;
    readonly excerpt?: string | undefined;
    readonly line?: number | undefined;
    readonly history?: boolean;
    readonly archived?: boolean;
}) {
    const badge = reason ? undefined : state(entry);
    const attention =
        entry.conflict || entry.status === "conflicting"
            ? "text-red-300"
            : "text-amber-300";
    const date = formatDateTimeParts(entry.updatedAt)[0];
    return (
        <Link
            to="/knowledge"
            id={prefix + "-" + entry.id}
            search={{
                page: entry.id,
                ...(line && !history && !archived && { line, atVersion: entry.version }),
                ...(history && { history: true as const }),
                ...(archived && { archived: true as const }),
            }}
            hash={true}
            resetScroll={false}
            hashScrollIntoView={false}
            aria-current={selected === entry.id ? "true" : undefined}
            className="group grid min-w-0 grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-x-3 gap-y-1 px-4 py-3.5 transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-current:bg-accent-400/10 motion-reduce:transition-none sm:px-5"
        >
            <KnowledgeIcon
                icon={symbol(entry)}

                size={18}
                className="mt-0.5 text-primary-300 group-hover:text-accent-300"
            />
            <span className="flex min-w-0 items-start gap-2 text-sm font-medium wrap-anywhere text-primary-100">
                <span className="min-w-0">
                    <BreakableName>{entry.title}</BreakableName>
                </span>
                {entry.private && (
                    <LockKeyhole
                        aria-label="Private"
                        size={15}
                        className="mt-0.5 text-primary-400"
                    />
                )}
                {badge && (
                    <span className="shrink-0">
                        <Badge tone={badge[1]}>{badge[0]}</Badge>
                    </span>
                )}
            </span>
            <span className="mt-0.5">
                <OpenArrow />
            </span>
            {excerpt && (
                <span className="col-span-2 col-start-2 line-clamp-3 text-sm leading-relaxed wrap-anywhere text-primary-300">
                    {excerpt}
                </span>
            )}
            <span className="col-span-2 col-start-2 flex min-w-0 flex-wrap items-center gap-x-2.5 gap-y-1 text-xs leading-5 wrap-anywhere text-primary-400">
                {reason ? (
                    <span
                        className={
                            reason.group === "library" ? "text-primary-300" : attention
                        }
                    >
                        {reason.label}
                    </span>
                ) : (
                    <span>{entry.kind ? kinds[entry.kind][2] : "Memory"}</span>
                )}
                {entry.area && <span>{entry.area}</span>}
                {history && (
                    <span className="inline-flex items-center gap-1">
                        <UserRound size={13} aria-hidden="true" />v{entry.version} ·{" "}
                        {entry.editor}
                    </span>
                )}
                {entry.links.length > 0 && (
                    <span
                        className="inline-flex items-center gap-1 tabular-nums"
                        aria-label={
                            entry.links.length === 1
                                ? "1 related page"
                                : entry.links.length + " related pages"
                        }
                    >
                        <Link2 aria-hidden="true" size={14} />
                        {entry.links.length}
                    </span>
                )}
                <time className="tabular-nums" dateTime={entry.updatedAt}>
                    {date}
                </time>
            </span>
        </Link>
    );
}
