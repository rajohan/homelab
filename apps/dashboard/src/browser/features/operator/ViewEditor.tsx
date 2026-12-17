import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { Button, ErrorNotice, IconButton, Input, Notice, Switch } from "@homelab/ui";
import { useMutation } from "@tanstack/react-query";
import { ArrowLeft, Check, Trash2, X } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { DashboardError } from "../../api/mcp";
import { sameView, viewLabel, type ViewSettings } from "./savedViews";

type Contract = ToolContracts["ops_workspace_views"];
type List = Contract["unpagedOutput"];

/** Edit a name independently of its settings. Changing a filter requires a deliberate replacement.
 * @param props - A snapshot of the list being edited, the current criteria and the completion callback.
 * @returns The form or an inline removal confirmation for one view.
 */
export function ViewEditor({
    section,
    index,
    list,
    current,
    onDone,
    onRefresh,
}: {
    readonly section: Contract["input"]["section"];
    readonly index: number;
    readonly list: List;
    readonly current: ViewSettings;
    readonly onRefresh: () => Promise<void>;
    readonly onDone: (saved?: List) => void;
}) {
    const source = list.views[index];
    const [name, setName] = useState(source?.name ?? "");
    const [replace, setReplace] = useState(false);
    const [remove, setRemove] = useState(false);
    const field = useRef<HTMLInputElement>(null);
    const back = useRef<HTMLButtonElement>(null);
    const next = name.trim();
    const taken = list.views.some(
        (view, i) => i !== index && view.name.toLowerCase() === next.toLowerCase()
    );
    const criteria = source && !replace ? source : current;
    const write = useMutation({
        mutationFn: (views: List["views"]) =>
            api.workspace.saveViews.mutate({ section, revision: list.revision, views }),
        onSuccess: onDone,
        onError: onRefresh,
        retry: false,
    });
    const conflict = write.error instanceof DashboardError && write.error.status === 409;
    useLayoutEffect(() => {
        if (remove || write.isError) back.current?.focus();
        else field.current?.focus();
    }, [remove, write.isError]);
    if (conflict)
        return (
            <div className="space-y-3 p-4 text-sm">
                <ErrorNotice error={write.error} />
                <Button
                    ref={back}
                    fullWidth
                    size="sm"
                    variant="secondary"
                    icon={ArrowLeft}
                    onClick={() => onDone()}
                >
                    Back to saved views
                </Button>
            </div>
        );
    const invalid = !next || taken || (source?.name === next && !replace);
    function save() {
        if (invalid || remove || write.isPending) return;
        const item = { ...criteria, name: next };
        write.mutate(
            source
                ? list.views.map((view, i) => (i === index ? item : view))
                : [...list.views, item]
        );
    }
    return (
        <div className="@container/view-editor space-y-3 p-3 text-sm sm:p-4">
            {remove ? (
                <Notice tone="warning">
                    Delete the saved view “{source?.name}”? This keeps the underlying
                    records.
                </Notice>
            ) : (
                <>
                    <Input
                        ref={field}
                        aria-label="View name"
                        placeholder="View name"
                        maxLength={48}
                        value={name}
                        invalid={taken}
                        disabled={write.isPending}
                        onChange={(e) => setName(e.currentTarget.value)}
                        onKeyDown={(e) => {
                            if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                                e.preventDefault();
                                save();
                            }
                        }}
                    />
                    {taken && (
                        <Notice tone="warning">That name is already in use.</Notice>
                    )}
                    {source && !sameView(source, current) && (
                        <Switch
                            label="Use current filters and order"
                            checked={replace}
                            onChange={setReplace}
                            disabled={write.isPending}
                        />
                    )}
                    <p className="rounded-lg border border-primary-700 bg-primary-950 px-3 py-2 text-xs leading-5 wrap-anywhere text-primary-300">
                        {viewLabel(criteria)}
                    </p>
                    {!source && (
                        <p className="text-xs leading-5 text-primary-400">
                            Saved to your account across devices.
                        </p>
                    )}
                </>
            )}
            {write.isError && <ErrorNotice error={write.error} />}
            <div
                data-ui="action-group"
                className="flex flex-wrap items-center justify-end gap-2 @max-[15rem]/view-editor:gap-1.5 @max-[15rem]/view-editor:[&>button]:gap-1 @max-[15rem]/view-editor:[&>button]:px-1.5"
            >
                {source && !remove && (
                    <IconButton
                        variant="danger"
                        className="mr-auto sm:size-9"
                        label="Delete view"
                        icon={Trash2}
                        disabled={write.isPending}
                        onClick={() => {
                            write.reset();
                            setRemove(true);
                        }}
                    />
                )}
                <Button
                    ref={back}
                    size="sm"
                    icon={X}
                    variant="secondary"
                    disabled={write.isPending}
                    onClick={() => {
                        if (remove) {
                            write.reset();
                            setRemove(false);
                        } else onDone();
                    }}
                >
                    Cancel
                </Button>
                {remove ? (
                    <Button
                        size="sm"
                        variant="danger"
                        icon={Trash2}
                        busy={write.isPending}
                        onClick={() =>
                            write.mutate(list.views.filter((_, i) => i !== index))
                        }
                    >
                        Delete
                    </Button>
                ) : (
                    <Button
                        size="sm"
                        icon={Check}
                        disabled={invalid}
                        busy={write.isPending}
                        onClick={save}
                    >
                        Save
                    </Button>
                )}
            </div>
        </div>
    );
}
