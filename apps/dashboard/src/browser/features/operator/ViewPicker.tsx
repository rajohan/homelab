import type { Session } from "@homelab/contracts/generated/http";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Button,
    EmptyState,
    HeadingLabel,
    IconButton,
    Notice,
    QueryStatus,
} from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bookmark, BookmarkPlus, Check, Pencil, Undo2 } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import {
    currentView,
    type ListControls,
    prepareView,
    resolvedView,
    sameView,
    type SavedView,
    viewLabel,
    type ViewSettings,
} from "./savedViews";
import { ViewEditor } from "./ViewEditor";

type Bookmarks = ToolContracts["ops_workspace_views"]["unpagedOutput"];

/** Fetch just this user's bookmarks when the menu opens and check every choice at apply time.
 * @param props - The live list bindings and the popover's focus-restoring close function.
 * @returns The list of compatible views or a revision-bound inline editor.
 */
export function ViewPicker({
    controls,
    selected,
    previous,
    onSelect,
    onClose,
}: {
    readonly controls: ListControls;
    readonly selected: string | undefined;
    readonly previous: ViewSettings | undefined;
    readonly onSelect: (view?: SavedView) => void;
    readonly onClose: () => void;
}) {
    const client = useQueryClient();
    const owner = client.getQueryData<Session>(["identity", "session"])?.userId;
    const { section, order } = controls;
    const key = ["operator-views", owner, section] as const;
    const query = useQuery({
        queryKey: key,
        queryFn: ({ signal }) => api.workspace.views.query({ section }, { signal }),
        gcTime: 0,
        retry: false,
        refetchOnReconnect: false,
        refetchOnWindowFocus: false,
    });
    const [edit, setEdit] = useState<{ list: Bookmarks; index: number }>();
    const title = useRef<HTMLHeadingElement>(null);
    useLayoutEffect(() => {
        if (!edit) title.current?.focus({ preventScroll: true });
    }, [edit]);
    const data = query.data;
    const active = currentView(controls);
    const restore = previous && prepareView(controls, previous);
    const full = data && data.views.length >= 16;
    function clear() {
        if (!restore) return;
        restore();
        onSelect();
        onClose();
    }
    function done(result?: Bookmarks) {
        if (result) {
            const cached = client.getQueryData<Bookmarks>(key);
            if (edit && selected && edit.list.views[edit.index]?.name === selected) {
                if (result.views.length < edit.list.views.length) {
                    restore?.();
                    onSelect();
                } else {
                    const renamed = result.views[edit.index];
                    if (renamed) onSelect(resolvedView(renamed, order));
                }
            }
            if (cached && cached.revision === edit?.list.revision)
                client.setQueryData(key, result);
            else void client.invalidateQueries({ queryKey: key });
        }
        setEdit(undefined);
    }
    return (
        <div className="min-h-0 overflow-y-auto overscroll-contain">
            {!edit && (
                <header className="flex flex-wrap items-center justify-between gap-x-2 gap-y-1 border-b border-primary-700 bg-surface-heading px-4 py-2">
                    <h3
                        ref={title}
                        tabIndex={-1}
                        className="py-1 text-sm font-semibold outline-none"
                    >
                        <HeadingLabel icon={Bookmark} size={17}>
                            Saved views
                        </HeadingLabel>
                    </h3>
                    {restore && (
                        <Button
                            size="sm"
                            variant="secondary"
                            icon={Undo2}
                            title={previous && "Restore " + viewLabel(previous, order)}
                            onClick={clear}
                        >
                            Clear view
                        </Button>
                    )}
                </header>
            )}
            {edit ? (
                <ViewEditor
                    section={section}
                    index={edit.index}
                    list={edit.list}
                    current={active}
                    order={order}
                    onDone={done}
                    onRefresh={() => client.invalidateQueries({ queryKey: key })}
                />
            ) : (
                <div className="space-y-3 p-3">
                    {previous && !restore && (
                        <Notice tone="warning">
                            Previous filters are no longer available.
                        </Notice>
                    )}
                    <QueryStatus query={query} label="Loading views…" />
                    {data && !query.isError && (
                        <>
                            {full && (
                                <Notice tone="neutral">
                                    <strong>16 of 16 views saved</strong>
                                    <span className="block text-primary-400">
                                        Edit to replace or delete a view.
                                    </span>
                                </Notice>
                            )}
                            {data.views.length === 0 ? (
                                <EmptyState message="No saved views for this list." />
                            ) : (
                                <ul className="space-y-1">
                                    {data.views.map((item, index) => {
                                        const view = resolvedView(item, order);
                                        const current =
                                            selected === item.name &&
                                            sameView(active, view);
                                        const apply = current
                                            ? restore
                                            : prepareView(controls, view);
                                        return (
                                            <li
                                                key={item.name}
                                                className="flex min-w-0 items-start gap-2"
                                            >
                                                <button
                                                    type="button"
                                                    aria-pressed={current}
                                                    className="group flex min-h-11 min-w-0 flex-1 items-start gap-2 rounded-lg p-2 text-left text-sm transition-colors hover:enabled:bg-primary-800 disabled:text-primary-400 aria-pressed:bg-accent-400/10 aria-pressed:text-accent-300"
                                                    disabled={!apply}
                                                    onClick={() => {
                                                        if (current) return clear();
                                                        if (!apply) return;
                                                        apply();
                                                        onSelect(view);
                                                        onClose();
                                                    }}
                                                >
                                                    <span className="min-w-0 flex-1">
                                                        <span className="block font-medium wrap-anywhere">
                                                            {item.name}
                                                        </span>
                                                        <span className="line-clamp-2 text-xs leading-5 wrap-anywhere text-primary-400">
                                                            {current || apply
                                                                ? viewLabel(view, order)
                                                                : "Filter unavailable. Edit to replace."}
                                                        </span>
                                                    </span>
                                                    {current && (
                                                        <Check
                                                            size={16}
                                                            className="mt-0.5 shrink-0"
                                                            aria-hidden="true"
                                                        />
                                                    )}
                                                </button>
                                                <IconButton
                                                    icon={Pencil}
                                                    className="mt-1.5"
                                                    label={"Edit view " + item.name}
                                                    onClick={() =>
                                                        setEdit({ list: data, index })
                                                    }
                                                />
                                            </li>
                                        );
                                    })}
                                </ul>
                            )}
                            {!full && (
                                <Button
                                    icon={BookmarkPlus}
                                    fullWidth
                                    variant="secondary"
                                    onClick={() => setEdit({ list: data, index: -1 })}
                                >
                                    Save current view
                                </Button>
                            )}
                        </>
                    )}
                </div>
            )}
        </div>
    );
}
