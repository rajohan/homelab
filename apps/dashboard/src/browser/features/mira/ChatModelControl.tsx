import type { MiraChatSettings, MiraModel } from "@homelab/contracts/mira";
import { Popover, type PopoverControl } from "@homelab/ui";
import { Brain, ChevronDown, CircleAlert, Cpu, UsersRound, Zap } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { modelName, ownThinking, thinkingName } from "./modelChoices";

/** Display the current run's frozen model choices or the conversation's next-run choices.
 * @returns A model settings trigger that also works as a read-only summary for archived chats.
 */
export function ChatModelControl({
    controlRef,
    model,
    modelId,
    partner,
    settings,
    resolved,
    active,
    fresh,
    loading,
    archived,
    children,
}: {
    readonly controlRef?: Ref<PopoverControl>;
    readonly model: MiraModel | undefined;
    readonly modelId: string | null;
    readonly partner?: string | undefined;
    readonly settings: Pick<MiraChatSettings, "effort" | "serviceTier">;
    readonly resolved: boolean;
    readonly active: boolean;
    readonly fresh: boolean;
    readonly loading: boolean;
    readonly archived: boolean;
    readonly children: (controls: { close: () => void }) => ReactNode;
}) {
    const effort = settings.effort ?? (resolved ? null : model?.defaultReasoningEffort);
    const tier = settings.serviceTier ?? (resolved ? null : model?.defaultServiceTier);
    const speed = model?.serviceTiers.find((entry) => entry.id === tier)?.name ?? tier;
    const name =
        model?.displayName ||
        (modelId && modelName(undefined, modelId)) ||
        (loading ? "Loading model…" : "Model unavailable");
    let thinking = effort ? thinkingName(effort) : null;
    if (!thinking && model?.supportedReasoningEfforts.length)
        thinking = ownThinking(model);
    const speedLabel = speed || (model?.serviceTiers.length ? "Standard" : null);
    const unavailable =
        !resolved &&
        !loading &&
        (!fresh ||
            !model ||
            (!!effort &&
                !model.supportedReasoningEfforts.some(
                    (entry) => entry.reasoningEffort === effort
                )) ||
            (!!tier && !model.serviceTiers.some((entry) => entry.id === tier)));
    const runScope = resolved ? "Current run" : "Requested for this run";
    const scope = active ? runScope : "Next run";
    const ModelIcon = partner ? UsersRound : Cpu;
    const iconColor = partner ? "text-accent-300" : "text-primary-300";
    const label = [
        scope,
        name,
        partner && `Collaborating with ${partner}`,
        thinking && thinking + " thinking",
        speedLabel && speedLabel + " speed",
        unavailable && "Model settings unavailable",
    ]
        .filter(Boolean)
        .join(" · ");
    // With too little room for its words the model shows its icon alone, amber when its
    // settings are unavailable; the label names everything.
    const summary = (
        <>
            <span className="inline-flex max-w-full min-w-0 items-center gap-1 font-semibold text-primary-100">
                <ModelIcon
                    size={13}
                    aria-hidden="true"
                    className={`shrink-0 ${unavailable ? "text-amber-300 @min-[36rem]/chat-tools:text-primary-300" : iconColor}`}
                />
                <span className="hidden truncate @min-[13rem]/chat-tools:inline">
                    {name}
                    {partner && ` + ${partner}`}
                </span>
            </span>
            {thinking && (
                <span className="hidden max-w-full min-w-0 items-center gap-1 text-primary-300 @min-[23rem]/chat-tools:inline-flex">
                    <Brain size={13} aria-hidden="true" className="shrink-0" />
                    <span className="truncate">{thinking}</span>
                </span>
            )}
            {speedLabel && (
                <span className="hidden max-w-full min-w-0 items-center gap-1 text-primary-300 @min-[36rem]/chat-tools:inline-flex">
                    <Zap size={13} aria-hidden="true" className="shrink-0" />
                    <span className="truncate">{speedLabel}</span>
                </span>
            )}
            {unavailable && (
                <CircleAlert
                    size={13}
                    aria-hidden="true"
                    className="hidden shrink-0 text-amber-300 @min-[36rem]/chat-tools:block"
                />
            )}
            {!archived && (
                <ChevronDown
                    size={13}
                    aria-hidden="true"
                    className="hidden shrink-0 text-primary-400 @min-[36rem]/chat-tools:block"
                />
            )}
        </>
    );
    return (
        <Popover
            controlRef={controlRef}
            triggerStyle="label"
            layout="feed"
            triggerClassName="max-w-full min-w-0 flex-nowrap justify-start gap-2 px-1.5 py-1 text-xs font-medium disabled:opacity-100 @max-[36rem]/chat-tools:min-w-11 @max-[13rem]/chat-tools:justify-center"
            trigger={summary}
            disabled={archived}
            label={archived ? label : `Model for this chat. ${label}`}
            anchor="bottom start"
            panelClassName="w-96"
        >
            {children}
        </Popover>
    );
}
