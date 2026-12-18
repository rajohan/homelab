import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Button,
    ErrorNotice,
    FormField,
    IconButton,
    Input,
    Notice,
    Switch,
} from "@homelab/ui";
import { useMutation } from "@tanstack/react-query";
import { ArrowLeft, Check, CircleX, ListFilter, Trash2 } from "lucide-react";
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
        <div className="@container/view-editor text-sm">
            <div className="space-y-3 p-4">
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
                        <p
                            className="flex items-start gap-2 text-sm leading-5 wrap-anywhere text-primary-300"
                            aria-live="polite"
                        >
                            <ListFilter
                                size={16}
                                aria-hidden="true"
                                className="mt-0.5 shrink-0 text-primary-400"
                            />
                            <bdi>{viewLabel(criteria)}</bdi>
                        </p>
                        {source && !sameView(source, current) && (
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
                className="flex items-center gap-2 border-t border-primary-700 p-3 @max-[17rem]/view-editor:gap-1.5 [&>button]:min-h-form-control @max-[17rem]/view-editor:[&>button]:gap-1 @max-[17rem]/view-editor:[&>button]:px-1 @max-[14rem]/view-editor:[&>button.flex-1>svg]:hidden"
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
