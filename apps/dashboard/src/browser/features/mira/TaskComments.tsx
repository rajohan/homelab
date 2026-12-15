import {
    type MiraAgent,
    miraProgressMaxLength,
    type TaskProgressNote,
} from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    ErrorNotice,
    formatDateTime,
    IconButton,
    Markdown,
    type MarkdownFieldHandle,
    Notice,
    Timestamp,
} from "@homelab/ui";
import {
    Bot,
    CalendarClock,
    Check,
    Pencil,
    Server,
    Trash2,
    Workflow,
    X,
} from "lucide-react";
import { useEffectEvent, useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { namedAgent } from "./agentAppearance";
import { AgentLabel } from "./AgentLabel";
import { DashboardMarkdownField } from "./DashboardMarkdownField";
import { MESSAGE_ACTION_SIZE } from "./messageAction";

function author(note: TaskProgressNote, agents: readonly MiraAgent[] | undefined) {
    if (note.operatorAuthored) return <AgentLabel agent="operator">You</AgentLabel>;
    if (note.agent)
        return (
            <AgentLabel agent={namedAgent(note.agent, agents)}>
                <span className="sr-only">Agent </span>
                {note.agent}
            </AgentLabel>
        );
    const { actor } = note;
    if (actor === "system:review" || actor.startsWith("system:jobs:"))
        return <AgentLabel icon={Server}>Homelab</AgentLabel>;
    if (actor.startsWith("automation:"))
        return <AgentLabel icon={Workflow}>Automation</AgentLabel>;
    if (actor === "mira:scheduler")
        return <AgentLabel icon={CalendarClock}>Scheduler</AgentLabel>;
    if (actor.startsWith("mira:")) return <AgentLabel icon={Bot}>Agent</AgentLabel>;
    return <AgentLabel>Unknown</AgentLabel>;
}

type Draft = { original: TaskProgressNote; kind: "edit" | "delete"; text: string };

/** Keep an edit in the progress list, even if the current page changes during a refresh.
 * @param props - Task scope, current notes, available agent profiles and read failure state.
 * @returns Attributed comments and receipts with author-only actions on editable notes.
 */
export function TaskComments({
    id,
    notes,
    agents,
    disabled,
}: {
    readonly id: string;
    readonly notes: readonly TaskProgressNote[];
    readonly agents: readonly MiraAgent[] | undefined;
    readonly disabled: boolean;
}) {
    const [draft, setDraft] = useState<Draft>();
    const list = useRef<HTMLFieldSetElement>(null);
    const cancel = useRef<HTMLButtonElement>(null);
    const editor = useRef<MarkdownFieldHandle>(null);
    const trigger = useRef<HTMLButtonElement>(null);
    const missing = !!draft && !notes.some((note) => note.id === draft.original.id);
    const rows = missing && draft ? [draft.original, ...notes] : notes;

    function close(deleted = false) {
        const origin = trigger.current;
        const item = origin?.closest("article");
        const focus = deleted
            ? (item?.nextElementSibling ?? item?.previousElementSibling)
            : origin;
        setDraft(undefined);
        requestAnimationFrame(() => {
            const target =
                focus instanceof HTMLElement && focus.isConnected ? focus : list.current;
            target?.focus({ preventScroll: true });
        });
    }
    const change = useOperation(
        (input: Draft, signal) => {
            const { revision } = input.original;
            if (!revision) throw new Error("This comment can no longer be changed.");
            return api.mira.tasks.changeProgress.mutate(
                {
                    taskId: id,
                    id: input.original.id,
                    revision,
                    change:
                        input.kind === "edit"
                            ? { kind: "edit", text: input.text.trim() }
                            : { kind: "delete" },
                },
                { signal }
            );
        },
        () => close(draft?.kind === "delete")
    );
    function start(
        kind: Draft["kind"],
        note: TaskProgressNote,
        button: HTMLButtonElement
    ) {
        change.reset();
        trigger.current = button;
        setDraft({ kind, text: note.content, original: note });
    }
    const escape = useEffectEvent((event: KeyboardEvent) => {
        if (
            event.key !== "Escape" ||
            event.isComposing ||
            event.defaultPrevented ||
            !(event.target instanceof Element) ||
            !event.target.closest("form")
        )
            return;
        event.preventDefault();
        if (!change.isPending) close();
    });
    useLayoutEffect(() => {
        const node = list.current;
        if (!node || !draft?.kind) return;
        const key = (event: KeyboardEvent) => escape(event);
        node.addEventListener("keydown", key);
        if (draft.kind === "delete") cancel.current?.focus({ preventScroll: true });
        else editor.current?.focus();
        return () => node.removeEventListener("keydown", key);
    }, [draft?.kind]);
    return (
        <fieldset
            ref={list}
            aria-label="Task comments"
            tabIndex={-1}
            className="@container/comment grid min-w-0 grid-cols-1 gap-3 rounded-md outline-accent-300 empty:hidden focus-visible:outline-2"
        >
            {rows.map((entry) => {
                const active = entry.id === draft?.original.id ? draft : undefined;
                const stale =
                    active && (missing || active.original.revision !== entry.revision);
                const editing = active?.kind === "edit";
                const busy = change.isPending;
                const blocked = !!stale || disabled || busy;
                const value = active?.text.trim() ?? "";
                const valid =
                    !editing ||
                    (value !== "" &&
                        value !== entry.content &&
                        value.length <= miraProgressMaxLength);
                return (
                    <article
                        key={entry.id}
                        tabIndex={-1}
                        className="min-w-0 space-y-2 rounded-xl border border-primary-700 bg-surface-card p-3 outline-accent-300 focus-visible:outline-2"
                    >
                        <header className="-me-2 flex min-w-0 items-center justify-between gap-1">
                            <div className="flex min-h-7 min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-xs wrap-anywhere text-primary-400 sm:pointer-fine:min-h-4">
                                {author(entry, agents)}
                                <Timestamp
                                    value={entry.createdAt}
                                    className="@max-[20rem]/comment:order-last @max-[20rem]/comment:basis-full @max-[20rem]/comment:tracking-tight"
                                />
                                {entry.editedAt && (
                                    <time
                                        dateTime={entry.editedAt}
                                        title={formatDateTime(entry.editedAt)}
                                    >
                                        Edited
                                    </time>
                                )}
                            </div>
                            {entry.operatorAuthored && entry.revision && (
                                <div
                                    className="-my-2 flex shrink-0 items-center gap-1"
                                    hidden={!!active}
                                >
                                    <IconButton
                                        label="Edit comment"
                                        icon={Pencil}
                                        className={MESSAGE_ACTION_SIZE}
                                        disabled={disabled || !!draft}
                                        onClick={(event) =>
                                            start("edit", entry, event.currentTarget)
                                        }
                                    />
                                    <IconButton
                                        label="Delete comment"
                                        icon={Trash2}
                                        variant="danger"
                                        className={MESSAGE_ACTION_SIZE}
                                        disabled={disabled || !!draft}
                                        onClick={(event) =>
                                            start("delete", entry, event.currentTarget)
                                        }
                                    />
                                </div>
                            )}
                        </header>
                        {(!editing || (stale && !missing)) && (
                            <Markdown
                                externalImages={entry.operatorAuthored ? "show" : "ask"}
                            >
                                {entry.content}
                            </Markdown>
                        )}
                        {active && (
                            <form
                                className="space-y-3"
                                onSubmit={(event) => {
                                    event.preventDefault();
                                    if (valid && !blocked) change.mutate(active);
                                }}
                            >
                                {stale && (
                                    <Notice tone="warning">
                                        {missing
                                            ? "This comment is no longer in the list."
                                            : "This comment changed while you were editing. The latest version is above."}
                                    </Notice>
                                )}
                                {editing ? (
                                    <DashboardMarkdownField
                                        label="Edit comment"
                                        ref={editor}
                                        hideLabel
                                        maxLength={miraProgressMaxLength}
                                        value={active.text}
                                        required
                                        disabled={busy}
                                        onChange={(text) => setDraft({ ...active, text })}
                                    />
                                ) : (
                                    !stale && (
                                        <p className="text-sm text-primary-200">
                                            Delete this comment? This cannot be undone.
                                        </p>
                                    )
                                )}
                                {change.error && <ErrorNotice error={change.error} />}
                                <ActionGroup>
                                    <Button
                                        ref={cancel}
                                        variant="secondary"
                                        icon={X}
                                        size="sm"
                                        disabled={busy}
                                        onClick={() => close()}
                                    >
                                        Cancel
                                    </Button>
                                    <Button
                                        type="submit"
                                        variant={editing ? "primary" : "danger"}
                                        icon={editing ? Check : Trash2}
                                        size="sm"
                                        disabled={blocked || !valid}
                                        busy={busy}
                                    >
                                        {editing ? "Save changes" : "Delete"}
                                    </Button>
                                </ActionGroup>
                            </form>
                        )}
                    </article>
                );
            })}
        </fieldset>
    );
}
