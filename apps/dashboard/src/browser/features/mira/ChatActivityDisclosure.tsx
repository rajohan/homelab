import { ArrowDown, ChevronDown, type LucideIcon } from "lucide-react";
import { type ReactNode, useId } from "react";

import { Elapsed } from "./Elapsed";

/** One control in the transcript's single work row. Only its first control uses spare room for detail.
 * @param props - The action, current status, optional detail and whether it is open.
 * @returns A touch-sized compact control with a text alternative at every width.
 */
export function ChatActivityDisclosure({
    label,
    icon: Icon,
    count,
    summary,
    open,
    onToggle,
    phase,
    since,
    warning = false,
    children,
    controls,
    onLatest,
    steps = false,
}: {
    readonly label: string;
    readonly icon: LucideIcon;
    readonly count?: string | number | undefined;
    readonly summary?: string | undefined;
    readonly open: boolean;
    readonly onToggle: (button: HTMLButtonElement) => void;
    readonly phase?: string | undefined;
    readonly since?: string | null | undefined;
    readonly warning?: boolean;
    readonly children?: ReactNode;
    readonly controls?: string | undefined;
    readonly onLatest?: (() => void) | undefined;
    readonly steps?: boolean;
}) {
    const id = useId();
    const name = [label, count].filter((v) => v !== undefined).join(" ");
    const info = summary ? name + " · " + summary : name;
    const content = (
        <>
            {phase ? (
                <span
                    aria-hidden="true"
                    className="reasoning-mark shrink-0 text-accent-300"
                />
            ) : (
                <Icon
                    size={16}
                    aria-hidden="true"
                    className={warning ? "shrink-0 text-amber-300" : "shrink-0"}
                />
            )}
            <span
                data-work-label=""
                className={
                    phase
                        ? "phase-label min-w-0 truncate font-medium"
                        : "min-w-0 truncate font-medium"
                }
            >
                {label}
            </span>
            {count !== undefined && (
                <span
                    data-work-count=""
                    className="shrink-0 text-[0.6875rem] tabular-nums"
                >
                    {count}
                </span>
            )}
            {summary && (
                <span
                    id={id + "-summary"}
                    data-work-summary=""
                    className="min-w-0 flex-1 truncate text-primary-400"
                >
                    {summary}
                </span>
            )}
            {since && (
                <span data-work-time="">
                    <Elapsed since={since} label="Started" />
                </span>
            )}
        </>
    );
    if (!children && !controls)
        return (
            <div
                data-work-control=""
                className="flex min-w-0 items-center gap-1.5 px-2 text-xs text-primary-300"
                data-phase={phase}
                title={info}
            >
                {content}
            </div>
        );
    return (
        <>
            <div
                data-work-control=""
                className="flex min-w-0 items-center rounded-lg"
                data-jump={(open && !!onLatest) || undefined}
            >
                <button
                    type="button"
                    data-work-action=""
                    data-phase={phase}
                    data-steps={steps ? "" : undefined}
                    aria-expanded={open}
                    aria-controls={open ? (controls ?? id) : undefined}
                    aria-label={name}
                    aria-describedby={summary ? id + "-summary" : undefined}
                    title={info}
                    onClick={(e) => onToggle(e.currentTarget)}
                    className="group/action flex min-h-11 min-w-0 flex-1 cursor-pointer items-center gap-1.5 rounded-lg px-2 text-left text-xs text-primary-300 hover:bg-white/7 hover:text-white focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-expanded:bg-accent-400/12 aria-expanded:text-accent-300 motion-safe:transition-colors pointer-fine:min-h-9"
                >
                    {content}
                    {children && (
                        <ChevronDown
                            data-work-chevron=""
                            className="shrink-0 text-primary-400 group-aria-expanded/action:rotate-180 motion-safe:transition-transform"
                            size={14}
                            aria-hidden="true"
                        />
                    )}
                </button>
                {open && onLatest && (
                    <button
                        type="button"
                        title="Latest activity"
                        aria-label="Latest activity"
                        aria-controls={id}
                        onClick={onLatest}
                        className="group/latest relative grid size-11 shrink-0 cursor-pointer place-items-center rounded-e-lg text-accent-300 before:absolute before:inset-y-2.5 before:inset-s-0 before:w-px before:bg-white/12 hover:text-primary-50 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-safe:transition-colors pointer-fine:size-9"
                    >
                        <ArrowDown
                            size={16}
                            aria-hidden
                            className="motion-safe:transition-transform motion-safe:group-hover/latest:translate-y-0.5"
                        />
                    </button>
                )}
            </div>
            {open && children && (
                <div
                    id={id}
                    className="assignment-detail col-span-full row-start-2 mt-1 min-w-0 overflow-clip rounded-lg bg-surface-card"
                >
                    {children}
                </div>
            )}
        </>
    );
}
