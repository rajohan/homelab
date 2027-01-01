import type { MiraAgent } from "@homelab/contracts/mira";
import { Badge, CompactFilePath, formatDateTimeParts, MarkdownText } from "@homelab/ui";
import { ChevronRight } from "lucide-react";

import { namedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { type ActivityRow, describeActivity } from "./chatActivityPresentation";
import { ChatCommandOutput } from "./ChatCommandOutput";
import { durationLabel } from "./durationLabel";
import { toolOutcome } from "./statusTone";

/** Present a public milestone, a work note or an inspectable tool receipt.
 * @param props - The entry, optional actor at a handoff and local disclosure state.
 * @returns One time-stamped step. Only receipts with details act as controls.
 */
export function ChatActivityRow({
    row,
    agents,
    showActor,
    progress,
    onSelect,
    selected,
}: {
    readonly row: ActivityRow;
    readonly agents: readonly MiraAgent[] | undefined;
    readonly showActor: boolean;
    readonly progress: string | undefined;
    readonly onSelect: () => void;
    readonly selected: boolean;
}) {
    const [date, time] = formatDateTimeParts(row.createdAt);
    const { title, detail, code, search, icon: Icon } = describeActivity(row);
    const { label: state, tone } = toolOutcome(row);
    const actor = showActor && row.agent;
    const picture = actor ? namedAgent(actor, agents) : undefined;
    const live = row.state === "running";
    const receipt = row.kind === "tool";
    const stamp = date + " · " + time;
    const took = row.finishedAt && Date.parse(row.finishedAt) - Date.parse(row.createdAt);
    const path =
        !!detail &&
        !search &&
        !code &&
        (row.filePath || detail.includes("/") || detail.includes("\\"));
    const showState = receipt && (row.jobStatus || row.state !== "succeeded");
    let accent = "text-primary-400";
    if (tone === "danger") accent = "text-red-300";
    else if (tone === "warning") accent = "text-amber-300";
    else if (search || live || row.tool.startsWith("step_")) accent = "text-accent-300";
    else if (
        [
            "flow_completed",
            "review_approved",
            "run_finished",
            "assignment_finished",
            "plan_completed",
        ].includes(row.tool)
    )
        accent = "text-emerald-300";
    const marker = (
        <span
            aria-hidden="true"
            className={
                "relative z-1 mt-px grid size-5 shrink-0 place-items-center rounded-full bg-primary-800 " +
                accent
            }
        >
            {live ? <span className="reasoning-mark" /> : <Icon size={14} />}
        </span>
    );
    const clock = (
        <time
            dateTime={row.createdAt}
            title={stamp}
            className="col-start-3 shrink-0 text-[0.6875rem] leading-5 whitespace-nowrap text-primary-400 tabular-nums"
        >
            {time}
        </time>
    );
    // Notes, milestones and buttons share both trailing tracks, including
    // the empty chevron slot. A wrapped title cannot move the clock.
    const line =
        "grid w-full grid-cols-[1.25rem_minmax(0,1fr)_auto_0.875rem] items-start gap-x-2 p-2";
    const info = (
        <>
            {marker}
            <span className="min-w-0 flex-1">
                <span className="flex flex-wrap items-center gap-x-2 gap-y-0.5">
                    <span
                        className={
                            "min-w-0 flex-[1_1_7rem] text-primary-100 " +
                            (code ? "truncate font-mono" : "font-medium wrap-anywhere")
                        }
                    >
                        {title}
                    </span>
                    {row.tool === "web_search" &&
                        !live &&
                        row.command?.target &&
                        row.command.target !== "Web search" && (
                            <span className="text-[0.6875rem] text-accent-300">
                                {row.command.target}
                            </span>
                        )}
                    {showState ? (
                        <Badge
                            tone={tone}
                            className={
                                live && !row.jobStatus
                                    ? "@max-[19rem]/trail:sr-only"
                                    : undefined
                            }
                        >
                            {state}
                        </Badge>
                    ) : (
                        receipt && <span className="sr-only">{state}</span>
                    )}
                    {typeof row.command?.exitCode === "number" &&
                        row.command.exitCode !== 0 && (
                            <Badge tone="danger">Exit {row.command.exitCode}</Badge>
                        )}
                    {typeof took === "number" && took >= 1000 && (
                        <span className="text-[0.6875rem] text-primary-400 tabular-nums @max-[26rem]/trail:sr-only">
                            {durationLabel(took)}
                        </span>
                    )}
                </span>
                {detail &&
                    (!selected || code || (!!row.command && !search)) &&
                    (path ? (
                        <CompactFilePath
                            path={detail}
                            className="min-w-0 text-primary-300"
                        />
                    ) : (
                        <span
                            className={
                                receipt
                                    ? "line-clamp-2 wrap-anywhere text-primary-300"
                                    : "block wrap-anywhere text-primary-400"
                            }
                        >
                            {detail}
                        </span>
                    ))}
                {progress && (
                    <span className="block wrap-anywhere text-accent-300">
                        {progress}
                    </span>
                )}
            </span>
            {clock}
        </>
    );
    return (
        <li
            data-live={live || undefined}
            data-activity-event=""
            className="relative before:absolute before:inset-y-0 before:start-4.5 before:w-px before:bg-primary-700 first:before:top-4 last:before:bottom-[calc(100%-1rem)] only:before:hidden"
        >
            {actor && (
                <div className="relative flex items-center gap-2 bg-primary-800 px-2 pt-2.5 pb-1 text-xs font-medium text-primary-200">
                    {picture ? (
                        <AgentPicture agent={picture} size="sm" />
                    ) : (
                        <span className="grid size-5 place-items-center">
                            <Icon aria-hidden size={13} />
                        </span>
                    )}
                    <span className="min-w-0 wrap-anywhere">{actor}</span>
                </div>
            )}
            {row.kind === "note" && (
                <div className={line} title={stamp}>
                    {marker}
                    <div className="min-w-0 wrap-anywhere">
                        <span className="sr-only">Work note </span>
                        <MarkdownText>{row.message ?? ""}</MarkdownText>
                    </div>
                    {clock}
                </div>
            )}
            {row.kind === "event" && (
                <div className={line} title={stamp}>
                    {info}
                </div>
            )}
            {receipt && (
                <button
                    type="button"
                    title={stamp + " — " + title}
                    aria-expanded={selected}
                    data-selected-activity={selected || undefined}
                    onClick={onSelect}
                    className={
                        line +
                        " relative min-h-9 cursor-pointer rounded-lg text-left hover:bg-white/5 focus-visible:outline-accent-300 aria-expanded:bg-accent-400/10 pointer-coarse:min-h-11"
                    }
                >
                    {info}
                    <ChevronRight
                        size={14}
                        aria-hidden
                        className={
                            "mt-1 shrink-0 text-primary-400 motion-safe:transition-transform " +
                            ((search || !row.command) && selected ? "rotate-90" : "")
                        }
                    />
                    <span className="sr-only">
                        {code ? "View command output" : "View details"}
                    </span>
                </button>
            )}
            {selected && (
                <ChatCommandOutput
                    row={row}
                    progress={progress}
                    stateLabel={state}
                    onClose={onSelect}
                />
            )}
        </li>
    );
}
