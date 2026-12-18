import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    Button,
    ErrorNotice,
    FormField,
    HeadingLabel,
    IconButton,
    Input,
    Notice,
    Switch,
} from "@homelab/ui";
import { useMutation } from "@tanstack/react-query";
import {
    ArrowLeft,
    BookmarkPlus,
    Check,
    CircleX,
    ListFilter,
    Pencil,
    Trash2,
} from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { api } from "../../api/client";
import { DashboardError } from "../../api/mcp";
import {
    type ListControls,
    resolvedView,
    sameView,
    viewLabel,
    type ViewSettings,
} from "./savedViews";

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
    order,
    onDone,
    onRefresh,
}: {
    readonly section: Contract["input"]["section"];
    readonly index: number;
    readonly list: List;
    readonly current: ViewSettings;
    readonly order: ListControls["order"];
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
    const canReplace = source && !sameView(resolvedView(source, order), current);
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
    const action = source
        ? { icon: Pencil, title: "Edit view" }
        : { icon: BookmarkPlus, title: "Save view" };
    const heading = (
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-primary-700 bg-surface-heading px-4 py-3 @max-[18rem]/view-editor:px-3 @max-[18rem]/view-editor:py-2">
            <h3 className="text-sm font-semibold">
                <HeadingLabel icon={remove ? Trash2 : action.icon} size={17}>
                    {remove ? "Delete view" : action.title}
                </HeadingLabel>
            </h3>
            {!remove && !conflict && (
                <Badge aria-live="polite" className="min-w-0 gap-1.5 text-xs">
                    <ListFilter size={14} aria-hidden="true" className="shrink-0" />
                    <span className="sr-only">Filters and order</span>
                    <bdi className="min-w-0">{viewLabel(criteria, order)}</bdi>
                </Badge>
            )}
        </header>
    );
    if (conflict)
        return (
            <>
                {heading}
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
            </>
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
        <div className="@container/view-editor text-sm">
            {heading}
            <div className="space-y-3 p-4 @max-[18rem]/view-editor:space-y-2 @max-[18rem]/view-editor:px-3 @max-[18rem]/view-editor:py-2.5">
                {remove ? (
                    <Notice tone="warning">
                        Delete the saved view “{source?.name}”? This keeps the underlying
                        records.
                    </Notice>
                ) : (
                    <>
                        <FormField
                            label="View name"
                            error={taken ? "That name is already in use." : undefined}
                        >
                            <Input
                                ref={field}
                                maxLength={48}
                                value={name}
                                disabled={write.isPending}
                                onChange={(e) => setName(e.currentTarget.value)}
                                onKeyDown={(e) => {
                                    if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                                        e.preventDefault();
                                        save();
                                    }
                                }}
                            />
                        </FormField>
                        {canReplace && (
                            <Switch
                                label="Use current filters and order"
                                className="items-center"
                                checked={replace}
                                onChange={setReplace}
                                disabled={write.isPending}
                            />
                        )}
                    </>
                )}
                {write.isError && <ErrorNotice error={write.error} />}
            </div>
            <div
                data-ui="action-group"
                className="sticky bottom-0 flex items-center gap-2 border-t border-primary-700 bg-surface-panel px-4 py-3 @max-[18rem]/view-editor:px-3 @max-[18rem]/view-editor:py-2 @max-[17rem]/view-editor:gap-1.5 [&>button]:min-h-form-control @max-[17rem]/view-editor:[&>button]:gap-1 @max-[17rem]/view-editor:[&>button]:px-1 @max-[14rem]/view-editor:[&>button.flex-1>svg]:hidden"
            >
                {source && !remove && (
                    <IconButton
                        variant="danger"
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
                    className="min-w-0 flex-1"
                    icon={CircleX}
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
                        className="min-w-0 flex-1"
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
                        className="min-w-0 flex-1"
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
