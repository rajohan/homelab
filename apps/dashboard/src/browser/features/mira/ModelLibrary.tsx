import {
    ActionGroup,
    Button,
    Card,
    ErrorNotice,
    FormField,
    LoadingState,
    Modal,
    SectionHeader,
    Select,
} from "@homelab/ui";
import { Cpu, Save } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { FallbackModels } from "./FallbackModels";
import { useChatModels } from "./useChatModels";

/**
 * Show what each model can do, choose the model used when nothing else names one, and
 * the models background work falls back to.
 * @returns The model catalog with its capabilities and the default and fallback controls.
 */
export function ModelLibrary({ onClose }: { readonly onClose: () => void }) {
    const catalog = useChatModels();
    const models = catalog.data?.models ?? [];
    const fresh = !catalog.isError && !!catalog.data?.fresh;
    const [draft, setDraft] = useState<{ model: string | null; effort: string | null }>();
    const [fallbackDraft, setFallbackDraft] = useState<string[]>();
    const model = draft ? draft.model : (catalog.data?.chosenModel ?? null);
    const effort = draft ? draft.effort : (catalog.data?.chosenEffort ?? null);
    const fallbackModels = fallbackDraft ?? catalog.data?.fallbackModels ?? [];
    const selected = models.find((entry) => entry.model === model);
    const save = useOperation(() =>
        api.mira.defaultModel.mutate({ model, effort, fallbackModels })
    );
    // The catalog shows the saved choices from here on.
    const saved = () => {
        setDraft(undefined);
        setFallbackDraft(undefined);
    };
    const options = [
        { value: "", label: "The provider's default" },
        ...models.map((entry) => ({
            value: entry.model,
            label: entry.displayName || entry.model,
        })),
    ];
    if (model && !selected)
        options.push({ value: model, label: `${model} (unavailable)` });
    return (
        <Modal title="Models" onClose={onClose} size="wide">
            <div className="space-y-4">
                <SectionHeader title="Default model" icon={Cpu} />
                <p className="text-sm text-primary-300">
                    Used by tasks, reminders, automations and conversations that have not
                    chosen a model of their own.
                </p>
                {catalog.isPending && <LoadingState label="Loading models…" />}
                {catalog.error && <ErrorNotice error={catalog.error} />}
                {!fresh && !catalog.isPending && (
                    <p className="text-sm text-primary-300">
                        Reconnect Mira to change the default and fallback models.
                    </p>
                )}
                <form
                    className="space-y-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        void save
                            .mutateAsync(undefined)
                            .then(saved)
                            .catch(() => {});
                    }}
                >
                    <div className="grid gap-4 sm:grid-cols-2">
                        <FormField label="Model">
                            <Select
                                label="Default model"
                                value={model ?? ""}
                                disabled={!fresh || save.isPending}
                                options={options}
                                onChange={(next) => {
                                    const entry = models.find(
                                        (item) => item.model === next
                                    );
                                    setDraft({
                                        model: next || null,
                                        effort: entry?.supportedReasoningEfforts.some(
                                            (item) => item.reasoningEffort === effort
                                        )
                                            ? effort
                                            : null,
                                    });
                                }}
                            />
                        </FormField>
                        {selected && selected.supportedReasoningEfforts.length > 0 && (
                            <FormField label="Thinking">
                                <Select
                                    label="Default thinking level"
                                    value={effort ?? ""}
                                    disabled={!fresh || save.isPending}
                                    options={[
                                        {
                                            value: "",
                                            label: selected.defaultReasoningEffort
                                                ? `Default (${selected.defaultReasoningEffort})`
                                                : "Default",
                                        },
                                        ...selected.supportedReasoningEfforts.map(
                                            (entry) => ({
                                                value: entry.reasoningEffort,
                                                label:
                                                    entry.reasoningEffort
                                                        .charAt(0)
                                                        .toUpperCase() +
                                                    entry.reasoningEffort.slice(1),
                                            })
                                        ),
                                    ]}
                                    onChange={(next) =>
                                        setDraft({ model, effort: next || null })
                                    }
                                />
                            </FormField>
                        )}
                    </div>
                    <FallbackModels
                        owner="mira"
                        value={fallbackModels}
                        onChange={setFallbackDraft}
                        models={models}
                        fresh={fresh}
                        disabled={save.isPending}
                    />
                    {save.error && <ErrorNotice error={save.error} />}
                    <ActionGroup>
                        <Button
                            type="submit"
                            icon={Save}
                            disabled={
                                !fresh || (!draft && !fallbackDraft) || save.isPending
                            }
                        >
                            Save models
                        </Button>
                    </ActionGroup>
                </form>
                <SectionHeader title="What each model can do" icon={Cpu} />
                <div className="grid gap-3 sm:grid-cols-2">
                    {models.map((entry) => (
                        <Card key={entry.model} className="space-y-1">
                            <p className="text-sm font-medium text-primary-100">
                                {entry.displayName || entry.model}
                            </p>
                            <p className="text-xs text-primary-400">
                                {entry.provider === "claude"
                                    ? "Claude subscription"
                                    : "ChatGPT subscription"}
                                {entry.model === catalog.data?.defaultModel
                                    ? " · current default"
                                    : ""}
                            </p>
                            <p className="text-xs text-primary-300">
                                {entry.inputModalities.includes("image")
                                    ? "Reads text and images"
                                    : "Reads text only"}
                            </p>
                            <p className="text-xs text-primary-300">
                                {entry.supportedReasoningEfforts.length > 0
                                    ? `Thinking: ${entry.supportedReasoningEfforts
                                          .map((item) => item.reasoningEffort)
                                          .join(", ")}`
                                    : "No thinking levels"}
                            </p>
                            {entry.serviceTiers.length > 0 && (
                                <p className="text-xs text-primary-300">
                                    Speed:{" "}
                                    {entry.serviceTiers
                                        .map((item) => item.name)
                                        .join(", ")}
                                </p>
                            )}
                        </Card>
                    ))}
                </div>
                <p className="text-xs text-primary-400">
                    Every model searches the web and can produce images in chat. Images
                    are always made through the ChatGPT subscription.
                </p>
            </div>
        </Modal>
    );
}
