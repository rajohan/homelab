import { type MiraVoiceName, miraVoiceNames } from "@homelab/contracts/miraVoice";
import {
    Button,
    Card,
    ErrorNotice,
    FormField,
    IconButton,
    QueryStatus,
    Select,
} from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AudioLines, Play, Square } from "lucide-react";
import { useContext, useEffect, useState, useSyncExternalStore } from "react";

import { api } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";
import { useOperation } from "../operations/useOperation";
import { CallContext } from "./call/callContext";
import { MiraVoiceConnection } from "./voiceConnection";
import { voiceModels } from "./voiceModels";

/** Select a Live call model and one voice for new calls, spoken replies and read-aloud.
 * @returns An account preference with a playback-only, cancellable preview.
 */
export function VoiceSettings() {
    const identity = useIdentityClient();
    const { call } = useContext(CallContext);
    const [player] = useState(
        () => new MiraVoiceConnection("voice-preview", identity, () => {}, true)
    );
    const state = useSyncExternalStore(player.subscribe, player.snapshot);
    const client = useQueryClient();
    const catalog = useQuery(voiceModels);
    const [choice, setChoice] = useState<MiraVoiceName>();
    const [selected, setSelected] = useState<string>();
    const name = choice ?? catalog.data?.voice ?? "marin";
    const model = selected ?? catalog.data?.liveModel;
    const live = catalog.data?.liveModels ?? [];
    const changeModel = model && model !== catalog.data?.liveModel;
    const previewing = !call && state.readingId === "voice-preview";
    const save = useOperation(
        async (selection: { voice?: MiraVoiceName; liveModel?: string }, signal) => {
            const saved = await api.mira.voice.save.mutate(selection, { signal });
            client.setQueryData(
                voiceModels.queryKey,
                (previous) => previous && { ...previous, ...saved }
            );
            setChoice(undefined);
            setSelected(undefined);
            return saved;
        }
    );
    useEffect(() => {
        if (call) return;
        player.mount();
        return () => player.destroy();
    }, [call, player]);
    const models = catalog.data?.models;
    const sampleModel = models?.includes(state.model) ? state.model : models?.[0];
    return (
        <Card className="@container/voice space-y-4" aria-label="Mira's voice">
            <h3 className="flex items-center gap-3 border-b border-primary-700 pb-4 text-base font-semibold text-primary-50">
                <AudioLines size={20} aria-hidden="true" className="text-accent-300" />{" "}
                Mira’s voice
            </h3>
            <QueryStatus query={catalog} label="Loading voice…" source="Mira’s voice" />
            {catalog.data && (
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-end gap-x-2 gap-y-3 @min-[31rem]/voice:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] @min-[40rem]/voice:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto_auto]">
                    <div className="col-span-full min-w-0 @min-[31rem]/voice:col-span-1">
                        <FormField label="Call model">
                            <Select
                                value={model ?? ""}
                                disabled={save.isPending || live.length === 0}
                                options={[
                                    ...live.map((id) => ({ value: id, label: id })),
                                    ...(model && !live.includes(model)
                                        ? [
                                              {
                                                  value: model,
                                                  label:
                                                      model +
                                                      (catalog.data.configured
                                                          ? " (unavailable)"
                                                          : ""),
                                                  disabled: true,
                                              },
                                          ]
                                        : []),
                                ]}
                                onChange={(next) => {
                                    setSelected(next);
                                    save.reset();
                                }}
                            />
                        </FormField>
                    </div>
                    <FormField label="Voice">
                        <Select
                            value={name}
                            disabled={save.isPending}
                            onChange={(next) => {
                                player.stopSpeaking();
                                setChoice(next);
                                save.reset();
                            }}
                            options={miraVoiceNames.map((voice) => ({
                                value: voice,
                                label: voice[0]!.toUpperCase() + voice.slice(1),
                            }))}
                        />
                    </FormField>
                    <IconButton
                        variant="secondary"
                        className="size-form-control"
                        icon={previewing ? Square : Play}
                        label={previewing ? "Stop preview" : "Preview voice"}
                        disabled={!!call || !sampleModel}
                        onClick={() => {
                            if (!sampleModel) return;
                            player.selectVoice({ model: sampleModel, voice: name });
                            player.read({
                                id: "voice-preview",
                                role: "assistant",
                                content: "Hi, this is Mira. How can I help today?",
                                state: "completed",
                                attachmentIds: [],
                                createdAt: new Date().toISOString(),
                            });
                        }}
                    />
                    <Button
                        className="col-span-full @min-[40rem]/voice:col-span-1"
                        busy={save.isPending}
                        disabled={
                            save.isPending ||
                            (name === catalog.data.voice && !changeModel) ||
                            !!(changeModel && !live.includes(model))
                        }
                        onClick={() =>
                            save.mutate({
                                ...(name === catalog.data?.voice ? {} : { voice: name }),
                                ...(changeModel ? { liveModel: model } : {}),
                            })
                        }
                    >
                        Save changes
                    </Button>
                </div>
            )}
            {state.error && <ErrorNotice error={new Error(state.error)} />}
            {save.error && <ErrorNotice error={save.error} />}
            {catalog.data?.configured === false && (
                <p className="text-sm text-primary-300">Voice is not configured.</p>
            )}
        </Card>
    );
}
