import {
    ActionGroup,
    Badge,
    BreakableName,
    Button,
    Card,
    ErrorNotice,
    QueryStatus,
} from "@homelab/ui";
import {
    BrainCircuit,
    CircleX,
    Cpu,
    Save,
    SlidersHorizontal,
    Waypoints,
} from "lucide-react";
import { useId, useRef, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AgentPicture } from "./AgentPicture";
import { AgentUsageButton } from "./AgentUsageButton";
import { type MiraDefaultChoice, MiraDefaults } from "./MiraDefaults";
import { ownThinking, thinkingName } from "./modelChoices";
import type { WorkChoices } from "./useWorkChoices";

/** Show the saved model and its fallback, keeping uncommitted values out of the rest of the team.
 * @param props - The model catalog shared with the specialist editor.
 * @returns Mira's current choices and an inline editor with explicit save and cancel controls.
 */
export function DefaultModelsPanel({ choices }: { readonly choices: WorkChoices }) {
    const { catalog: query, fresh, models } = choices;
    const catalog = query.data;
    const editButton = useRef<HTMLButtonElement>(null);
    const body = useId();
    const editor = useRef<HTMLDivElement>(null);
    const [draft, setDraft] = useState<MiraDefaultChoice>();
    const saved = {
        model: catalog?.chosenModel ?? null,
        effort: catalog?.chosenEffort ?? null,
        fallbackModels: catalog?.fallbackModels ?? [],
    };
    const changed =
        !!draft &&
        (saved.model !== draft.model ||
            saved.effort !== draft.effort ||
            saved.fallbackModels[0] !== draft.fallbackModels[0]);
    const finish = () => {
        setDraft(undefined);
        requestAnimationFrame(() => editButton.current?.focus({ preventScroll: true }));
    };
    const save = useOperation(async (value: MiraDefaultChoice, signal) => {
        await api.mira.defaultModel.mutate(
            { ...value, fallbackModels: [...value.fallbackModels] },
            { signal }
        );
        await query.refetch();
    }, finish);
    const preferred = saved.model ?? models.find((m) => m.isDefault)?.model;
    const selected = models.find((m) => m.model === preferred);
    const display = (id?: string | null) =>
        models.find((m) => m.model === id)?.displayName || id || "None";
    const facts = [
        {
            label: "Model",
            icon: Cpu,
            value: preferred ? display(preferred) : "Provider default",
        },
        {
            label: "Thinking",
            icon: BrainCircuit,
            value: saved.effort
                ? thinkingName(saved.effort, selected)
                : ownThinking(selected),
        },
        { label: "Fallback", icon: Waypoints, value: display(saved.fallbackModels[0]) },
    ];
    return (
        <Card className="@container/defaults bg-[linear-gradient(100deg,color-mix(in_srgb,var(--color-accent-400)_9%,transparent),transparent_50%)]">
            <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-3 @min-[50rem]/defaults:grid-cols-[auto_minmax(0,1fr)_auto] @min-[50rem]/defaults:gap-6">
                <div className="flex min-w-0 items-center gap-3">
                    <AgentPicture
                        agent="mira"
                        size="lg"
                        className="@max-[19rem]/defaults:size-10"
                    />
                    <div className="min-w-0 space-y-1">
                        <h2 className="flex flex-wrap items-center gap-2 font-semibold text-primary-50">
                            Mira
                            {query.isSuccess && !fresh && (
                                <Badge tone="warning">Offline</Badge>
                            )}
                        </h2>
                        <p className="text-xs text-primary-400">Model defaults</p>
                    </div>
                </div>
                {catalog && !draft && (
                    <dl className="col-span-full row-start-2 flex min-w-0 flex-wrap gap-x-4 gap-y-1 border-t border-primary-700 pt-3 @min-[27rem]/defaults:grid @min-[27rem]/defaults:grid-cols-3 @min-[27rem]/defaults:gap-4 @min-[50rem]/defaults:col-span-1 @min-[50rem]/defaults:col-start-2 @min-[50rem]/defaults:row-start-1 @min-[50rem]/defaults:border-t-0 @min-[50rem]/defaults:pt-0">
                        {facts.map(({ label, value, icon: Icon }) => (
                            <div
                                key={label}
                                className="flex min-w-0 items-center gap-1.5 @min-[27rem]/defaults:block @min-[50rem]/defaults:border-s @min-[50rem]/defaults:border-primary-700 @min-[50rem]/defaults:ps-5"
                            >
                                <dt
                                    title={label}
                                    className="flex items-center gap-2 text-xs text-primary-400"
                                >
                                    <Icon aria-hidden="true" size={14} />
                                    <span className="@max-[27rem]/defaults:sr-only">
                                        {label}
                                    </span>
                                </dt>
                                <dd className="min-w-0 text-xs font-medium wrap-anywhere @min-[27rem]/defaults:mt-1 @min-[27rem]/defaults:text-start @min-[27rem]/defaults:text-sm">
                                    <BreakableName>{value}</BreakableName>
                                </dd>
                            </div>
                        ))}
                    </dl>
                )}
                <div className="col-start-2 row-start-1 flex items-center gap-2 @min-[50rem]/defaults:col-start-3">
                    <AgentUsageButton from="agents" />
                    {catalog && (
                        <Button
                            ref={editButton}
                            variant="secondary"
                            size="sm"
                            icon={SlidersHorizontal}
                            aria-label="Edit model defaults"
                            aria-expanded={!!draft}
                            aria-controls={body}
                            className="@max-[28rem]/defaults:size-11 @max-[28rem]/defaults:px-0"
                            disabled={!fresh || !!draft}
                            onClick={() => {
                                setDraft(saved);
                                requestAnimationFrame(() =>
                                    editor.current
                                        ?.querySelector<HTMLElement>(
                                            "button[aria-haspopup=listbox]"
                                        )
                                        ?.focus()
                                );
                            }}
                        >
                            <span className="@max-[28rem]/defaults:sr-only">Edit</span>
                        </Button>
                    )}
                </div>
            </div>
            <div id={body} ref={editor} className="mt-3 space-y-3 empty:hidden">
                <QueryStatus query={query} label="Loading models…" source="Models" />
                {catalog?.defaultModel && catalog.defaultModel !== preferred && (
                    <p className="text-sm wrap-anywhere text-amber-300">
                        {fresh ? "Active model" : "Last active model"} ·{" "}
                        {display(catalog.defaultModel)}
                    </p>
                )}
                {draft && (
                    <>
                        <div className="border-t border-primary-700 pt-3">
                            <MiraDefaults
                                value={draft}
                                onChange={setDraft}
                                choices={choices}
                                disabled={save.isPending}
                            />
                        </div>
                        {save.error && <ErrorNotice error={save.error} />}
                        <div className="ms-auto max-w-sm">
                            <ActionGroup>
                                <Button
                                    icon={CircleX}
                                    variant="secondary"
                                    disabled={save.isPending}
                                    onClick={() => {
                                        save.reset();
                                        finish();
                                    }}
                                >
                                    Cancel
                                </Button>
                                <Button
                                    icon={Save}
                                    busy={save.isPending}
                                    disabled={!fresh || !changed}
                                    onClick={() => save.mutate(draft)}
                                >
                                    Save defaults
                                </Button>
                            </ActionGroup>
                        </div>
                    </>
                )}
            </div>
        </Card>
    );
}
