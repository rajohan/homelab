import type { GitEntry, GitTarget } from "@homelab/contracts/mira";
import { Badge, Button, buttonStyles, ErrorNotice, Notice, Timestamp } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    CheckCheck,
    ChevronDown,
    ExternalLink,
    FileDiff,
    GitBranch,
    GitCommitHorizontal,
    GitPullRequest,
    Link2Off,
    Terminal,
} from "lucide-react";
import { type ReactNode, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { GitLocalChanges } from "./GitLocalChanges";
import { GitPullFiles } from "./GitPullFiles";
import { miraStatusTone } from "./statusTone";

function presentation(row: GitEntry) {
    if (row.kind === "link" || row.kind === "publication")
        return {
            Icon: GitPullRequest,
            label: row.number ? "Pull request" : "Publication",
        };
    if (row.kind === "snapshot") return { Icon: GitCommitHorizontal, label: "Workspace" };
    if (row.kind === "edit") return { Icon: FileDiff, label: "Workspace" };
    return { Icon: Terminal, label: "Check" };
}

/** Keep the published commit separate from the local snapshot or test evidence.
 * @param props - Scoped record, access to inspection, editing limits and expansion state.
 * @returns One expandable revision with explicit checks and a live PR inspection action.
 */
export function GitRevision({
    entry,
    target,
    canInspect,
    expanded,
    onToggle,
    readOnly,
}: {
    readonly entry: GitEntry;
    readonly target: GitTarget;
    readonly canInspect: boolean;
    readonly readOnly: boolean;
    readonly expanded: boolean;
    readonly onToggle: (button: HTMLButtonElement) => void;
}) {
    const { Icon, label } = presentation(entry);
    const [confirm, setConfirm] = useState(false);
    const unlink = useOperation((_: void, signal) =>
        api.mira.git.unlink.mutate({ id: entry.id, target }, { signal })
    );
    const source = entry.patch ?? entry.plan;
    const local = source && (
        <GitLocalChanges
            key={source}
            target={target}
            id={source}
            snapshot={!!entry.plan}
        />
    );
    const checkLabel = entry.passed ? "Passed check" : "View check";
    const actions = (inspect?: ReactNode) => (
        <>
            <div className="flex min-w-0 flex-wrap items-center gap-2 empty:hidden [&>*]:min-w-11 @max-[27rem]/diff:[&>*]:gap-1.5 @max-[27rem]/diff:[&>*]:px-2">
                {entry.checkId && (
                    <Link
                        to="/jobs"
                        title={checkLabel}
                        aria-label={checkLabel}
                        search={{ history: "code", check: entry.checkId }}
                        hash="history"
                        hashScrollIntoView={false}
                        className={buttonStyles({
                            size: "sm",
                            variant: "secondary",
                        })}
                    >
                        <CheckCheck aria-hidden="true" size={15} />
                        <span className="@max-[16rem]/diff:sr-only">
                            <span className="@max-[25rem]/diff:hidden">{checkLabel}</span>
                            <span className="@min-[25rem]/diff:hidden">
                                {entry.passed ? "Passed" : "Check"}
                            </span>
                        </span>
                    </Link>
                )}
                {entry.number && (
                    <a
                        href={"https://github.com/rajohan/homelab/pull/" + entry.number}
                        target="_blank"
                        title="Open PR"
                        aria-label="Open PR"
                        rel="noreferrer"
                        className={buttonStyles({
                            size: "sm",
                            variant: "secondary",
                        })}
                    >
                        <ExternalLink aria-hidden="true" size={15} />
                        <span className="@max-[13rem]/diff:sr-only">
                            <span className="@max-[20rem]/diff:hidden">Open </span>PR
                        </span>
                    </a>
                )}
                {inspect}
                {entry.canUnlink && !readOnly && !confirm && (
                    <Button
                        icon={Link2Off}
                        variant="ghost"
                        size="sm"
                        title="Unlink"
                        aria-label="Unlink"
                        onClick={() => setConfirm(true)}
                    >
                        <span className="@max-[16rem]/diff:sr-only">Unlink</span>
                    </Button>
                )}
            </div>
            {confirm && entry.canUnlink && !readOnly && (
                <div className="space-y-2 rounded-lg bg-white/4 p-3">
                    <p className="text-sm text-primary-100">
                        Remove this link? The pull request stays on GitHub.
                    </p>
                    <div className="flex flex-wrap justify-end gap-2">
                        <Button
                            size="sm"
                            variant="secondary"
                            disabled={unlink.isPending}
                            onClick={() => setConfirm(false)}
                        >
                            Cancel
                        </Button>
                        <Button
                            size="sm"
                            icon={Link2Off}
                            variant="danger"
                            busy={unlink.isPending}
                            onClick={() => unlink.mutate()}
                        >
                            Unlink
                        </Button>
                    </div>
                    {unlink.error && <ErrorNotice error={unlink.error} />}
                </div>
            )}
        </>
    );
    const status =
        entry.kind === "check" && entry.state === "completed" && !entry.passed
            ? "incomplete"
            : entry.state;
    return (
        <div className="min-w-0 overflow-clip rounded-2xl border border-white/10 bg-surface-card">
            <button
                type="button"
                onClick={(event) => {
                    setConfirm(false);
                    onToggle(event.currentTarget);
                }}
                aria-expanded={expanded}
                className="group/revision grid w-full min-w-0 cursor-pointer grid-cols-[auto_minmax(0,1fr)_auto] items-start gap-x-2 gap-y-1.5 p-3 text-left hover:bg-white/4 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-safe:transition-colors"
            >
                <Icon
                    size={17}
                    aria-hidden="true"
                    className="mt-0.5 shrink-0 text-accent-300"
                />
                <span className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-primary-300">
                    <span className="font-medium text-primary-200">
                        {label}
                        {entry.number && (
                            <span className="text-accent-300 tabular-nums">
                                {" "}
                                #{entry.number}
                            </span>
                        )}
                    </span>
                    <Badge
                        tone={
                            status === "incomplete" ? "warning" : miraStatusTone(status)
                        }
                        className="capitalize"
                    >
                        {status.replaceAll("_", " ")}
                    </Badge>
                </span>
                <ChevronDown
                    aria-hidden="true"
                    size={16}
                    className="mt-0.5 text-primary-400 group-aria-expanded/revision:rotate-180 motion-safe:transition-transform"
                />
                {entry.kind !== "link" && (
                    <span className="col-span-2 col-start-2 min-w-0 text-sm font-medium wrap-anywhere text-primary-50">
                        {entry.path ?? entry.title}
                    </span>
                )}
                <span className="col-span-2 col-start-2 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs text-primary-400">
                    {entry.head && (
                        <code className="text-primary-300" title={entry.head}>
                            {entry.head.slice(0, 8)}
                        </code>
                    )}
                    <Timestamp value={entry.updatedAt} />
                </span>
            </button>
            {expanded && (
                <div className="assignment-detail @container/diff space-y-3 border-t border-white/8 p-3">
                    {entry.branch && (
                        <p className="flex min-w-0 items-start gap-1.5 text-xs wrap-anywhere text-primary-300">
                            <GitBranch
                                aria-hidden="true"
                                size={14}
                                className="shrink-0"
                            />
                            <code>{entry.branch}</code>
                        </p>
                    )}
                    {entry.kind === "edit" && (
                        <p className="text-sm text-primary-300">
                            Edited in the workspace. A diff is available after the code
                            check produces a patch.
                        </p>
                    )}
                    {entry.base && (
                        <p className="text-xs text-primary-400">
                            Base <code title={entry.base}>{entry.base.slice(0, 8)}</code>
                        </p>
                    )}
                    {entry.number && canInspect ? (
                        <GitPullFiles
                            target={target}
                            number={entry.number}
                            recorded={entry.head}
                            local={local}
                            actions={actions}
                        />
                    ) : (
                        actions()
                    )}
                    {entry.number && !canInspect && (
                        <Notice tone="neutral" urgent={false}>
                            GitHub inspection unavailable.
                        </Notice>
                    )}
                    {(!entry.number || !canInspect) && local}
                    {entry.kind === "snapshot" && !source && (
                        <Notice tone="warning" urgent={false}>
                            This snapshot is no longer available.
                        </Notice>
                    )}
                </div>
            )}
        </div>
    );
}
