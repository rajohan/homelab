import type { HttpContracts } from "@homelab/contracts/generated/http";
import { ActionGroup, Button, Checkbox, ChoiceBar, Modal, Select } from "@homelab/ui";
import {
    Bot,
    CircleX,
    Clock3,
    Keyboard,
    Layers,
    Monitor,
    ShieldCheck,
    Square,
} from "lucide-react";
import { useState } from "react";

type ComputerConsentState = Extract<
    HttpContracts["desktopDialog"]["output"],
    { kind: "consent" }
>;

/** Present the Windows host's request and its local stop control.
 * @returns The shared dialog for choosing, approving or ending access on this PC.
 */
export function ComputerConsentDialog({
    state,
    send,
}: {
    readonly state: ComputerConsentState;
    readonly send: (choice: string) => void;
}) {
    const [target, setTarget] = useState("");
    const [foreground, setForeground] = useState(false);
    const hasTarget =
        !state.pickWindow ||
        state.windows.some((item) => item.value === target && !item.disabled);
    const stop = () => send("stop");
    const chooseMode = state.control && state.pickWindow;
    const passive = chooseMode ? "background" : "no";
    if (state.active) {
        return (
            <div className="flex h-dvh min-w-0 items-center gap-3 bg-surface-panel px-4 text-sm">
                <span className="relative grid size-9 shrink-0 place-items-center rounded-xl bg-accent-600 text-white">
                    <Bot aria-hidden size={20} />
                    <span className="absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full bg-emerald-400 ring-2 ring-surface-panel" />
                </span>
                <div className="min-w-0 flex-1">
                    <p
                        className="truncate font-semibold text-primary-50"
                        title={state.title}
                    >
                        {state.title}
                    </p>
                    <p className="flex min-w-0 items-center gap-1.5 text-xs leading-5 text-primary-300">
                        {state.selected && (
                            <>
                                <span className="truncate" title={state.selected}>
                                    {state.selected}
                                </span>
                                <span aria-hidden>·</span>
                            </>
                        )}
                        <span className="shrink-0 tabular-nums">{state.status}</span>
                    </p>
                </div>
                <Button
                    className="shrink-0"
                    size="sm"
                    variant="stop"
                    icon={Square}
                    onClick={stop}
                    aria-label="Stop access"
                >
                    Stop
                </Button>
            </div>
        );
    }
    return (
        <Modal
            title={state.title}
            description={state.origin}
            icon={Monitor}
            onClose={stop}
            footer={
                <ActionGroup>
                    <Button icon={CircleX} variant="secondary" onClick={stop}>
                        Decline
                    </Button>
                    <Button
                        icon={ShieldCheck}
                        disabled={
                            !hasTarget ||
                            Boolean(!chooseMode && state.foregroundLabel && !foreground)
                        }
                        onClick={() =>
                            send(
                                [
                                    "allow",
                                    state.pickWindow ? target : "screen",
                                    foreground ? "yes" : passive,
                                ].join(":")
                            )
                        }
                    >
                        {state.control ? "Allow control" : "Allow viewing"}
                    </Button>
                </ActionGroup>
            }
        >
            <div className="space-y-4 text-sm leading-6 text-primary-200">
                <p data-autofocus tabIndex={-1} className="outline-none">
                    {state.detail}
                </p>
                {state.pickWindow && (
                    <div>
                        <Select
                            label="Window to share"
                            value={target}
                            onChange={setTarget}
                            options={[
                                { value: "", label: "Choose a window", disabled: true },
                                ...state.windows,
                            ]}
                        />
                    </div>
                )}
                {chooseMode ? (
                    <div className="space-y-2">
                        <ChoiceBar
                            label="Window control"
                            fullWidth
                            size="field"
                            options={[
                                {
                                    value: "background",
                                    label: "Background",
                                    icon: Layers,
                                },
                                {
                                    value: "foreground",
                                    label: "Foreground",
                                    icon: Keyboard,
                                },
                            ]}
                            value={foreground ? "foreground" : "background"}
                            onChange={(next) => setForeground(next === "foreground")}
                        />
                        <p className="text-sm leading-5 text-primary-300">
                            {foreground
                                ? "Mira can bring this window forward, click and type."
                                : "Mira can click supported controls without taking focus."}
                        </p>
                    </div>
                ) : (
                    state.foregroundLabel && (
                        <div className="flex items-center gap-3">
                            <Checkbox
                                checked={foreground}
                                onChange={setForeground}
                                label={state.foregroundLabel}
                            />
                            <span>{state.foregroundLabel}</span>
                        </div>
                    )
                )}
                <p className="flex items-center gap-2 text-xs text-primary-400 tabular-nums">
                    <Clock3 aria-hidden size={14} />
                    {state.status}
                </p>
            </div>
        </Modal>
    );
}
