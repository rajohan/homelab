import type { Session } from "@homelab/contracts/generated/http";
import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { Button, EmptyState, HeadingLabel, IconButton, QueryStatus } from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bookmark, BookmarkPlus, Check, Pencil } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import {
    currentView,
    type ListControls,
    prepareView,
    sameView,
    viewLabel,
} from "./savedViews";
import { ViewEditor } from "./ViewEditor";

type Bookmarks = ToolContracts["ops_workspace_views"]["unpagedOutput"];

/** Fetch just this user's bookmarks when the menu opens and check every choice at apply time.
 * @param props - The live list bindings and the popover's focus-restoring close function.
 * @returns The list of compatible views or a revision-bound inline editor.
 */
export function ViewPicker({
    controls,
    onClose,
}: {
    readonly controls: ListControls;
    readonly onClose: () => void;
}) {
    const client = useQueryClient();
    const owner = client.getQueryData<Session>(["identity", "session"])?.userId;
    const { section } = controls;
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
    let icon = Bookmark;
    let heading = "Saved views";
    if (edit) {
        icon = edit.index === -1 ? BookmarkPlus : Pencil;
        heading = edit.index === -1 ? "Save view" : "Edit view";
    }
    const data = query.data;
    const active = currentView(controls);
    const full = data && data.views.length >= 16;
    function done(result?: Bookmarks) {
        if (result) {
            const previous = client.getQueryData<Bookmarks>(key);
            if (previous && previous.revision === edit?.list.revision)
                client.setQueryData(key, result);
            else void client.invalidateQueries({ queryKey: key });
        }
        setEdit(undefined);
    }
    return (
        <div className="min-h-0 overflow-y-auto overscroll-contain">
            <h3
                ref={title}
                tabIndex={-1}
                className="border-b border-primary-700 bg-surface-heading px-4 py-3 text-sm font-semibold outline-none"
            >
                <HeadingLabel icon={icon} size={17}>
                    {heading}
                </HeadingLabel>
            </h3>
            {edit ? (
                <ViewEditor
                    section={section}
                    index={edit.index}
                    list={edit.list}
                    current={active}
                    onDone={done}
                    onRefresh={() => client.invalidateQueries({ queryKey: key })}
                />
            ) : (
                <div className="space-y-3 p-3">
                    <QueryStatus query={query} label="Loading views…" />
                    {data && !query.isError && (
                        <>
                            {data.views.length === 0 ? (
                                <EmptyState message="No saved views for this list." />
                            ) : (
                                <ul className="space-y-1">
                                    {data.views.map((item, index) => {
                                        const apply = prepareView(controls, item);
                                        const current = sameView(active, item);
                                        return (
                                            <li
                                                key={item.name}
                                                className="flex min-w-0 items-start gap-2"
                                            >
                                                <button
                                                    type="button"
                                                    aria-current={current || undefined}
                                                    className="group flex min-h-11 min-w-0 flex-1 items-start gap-2 rounded-lg p-2 text-left text-sm transition-colors hover:enabled:bg-primary-800 disabled:text-primary-400 aria-current:bg-accent-400/10 aria-current:text-accent-300"
                                                    disabled={!apply}
                                                    onClick={() => {
                                                        apply?.();
                                                        onClose();
                                                    }}
                                                >
                                                    <span className="min-w-0 flex-1">
                                                        <span className="block font-medium wrap-anywhere">
                                                            {item.name}
                                                        </span>
                                                        <span className="line-clamp-2 text-xs leading-5 wrap-anywhere text-primary-400">
                                                            {apply
                                                                ? viewLabel(item)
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
                            <Button
                                icon={BookmarkPlus}
                                fullWidth
                                variant="secondary"
                                disabled={full}
                                onClick={() => setEdit({ list: data, index: -1 })}
                            >
                                Save current view
                            </Button>
                            {full && (
                                <p className="text-xs text-primary-400">
                                    Remove a view to save another.
                                </p>
                            )}
                        </>
                    )}
                </div>
            )}
        </div>
    );
}
