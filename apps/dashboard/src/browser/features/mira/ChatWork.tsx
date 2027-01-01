import type {
    MiraAgent,
    MiraMessage,
    MiraRun,
    MiraStepTarget,
} from "@homelab/contracts/mira";
import { useRef, useState } from "react";

import "./chat-work.css";
import { ChatChanges } from "./ChatChanges";
import type { ChatDisplaySettings } from "./chatDisplay";
import { GitShortcut } from "./GitShortcut";
import { LiveChatActivity } from "./LiveChatActivity";
import { usePanelEscape } from "./usePanelEscape";

export type WorkPanel = "activity" | "files" | "steps";
export interface WorkPanels {
    readonly panel: WorkPanel | undefined;
    readonly toggle: (panel: WorkPanel, button: HTMLButtonElement) => void;
}
export interface WorkSteps {
    readonly agents: readonly MiraAgent[] | undefined;
    readonly onGuide: ((step: MiraStepTarget["step"]) => void) | undefined;
    readonly selected: MiraStepTarget["step"] | undefined;
    readonly guidance: MiraMessage | undefined;
    readonly discussing: string | undefined;
    readonly onDiscuss: ((id: string) => void) | undefined;
}

/** Share one disclosure slot across steps, activity and files. Git opens the resizable workspace.
 * @param props - This conversation, the turn answering it and access to guidance and Git.
 * @returns One row in the message log. Questions and approvals stay with the composer.
 */
export function ChatWork({
    id,
    run,
    display,
    steps,
    hasGit,
    gitOpen,
    onGit,
}: {
    readonly id: string;
    readonly run: MiraRun | null;
    readonly display: ChatDisplaySettings;
    readonly steps: WorkSteps;
    readonly hasGit: boolean;
    readonly gitOpen: boolean;
    readonly onGit: (button: HTMLButtonElement) => void;
}) {
    const [open, setOpen] = useState<{ panel: WorkPanel; run: string | undefined }>();
    const trigger = useRef<HTMLButtonElement>(null);
    const active = run?.state === "running" || run?.state === "queued";
    const hidden =
        open?.panel === "files"
            ? !display.showFiles
            : open?.panel === "steps" && (!display.showActivity || open.run !== run?.id);
    const panel = hidden ? undefined : open?.panel;
    function toggle(next: WorkPanel, button: HTMLButtonElement) {
        trigger.current = button;
        setOpen(next === panel ? undefined : { panel: next, run: run?.id });
    }
    const panels = { panel, toggle };
    // Once a reference is in the composer, leave room to read and write.
    const discuss = steps.onDiscuss;
    const onDiscuss = discuss
        ? (flow: string) => {
              setOpen(undefined);
              discuss(flow);
          }
        : undefined;
    function close() {
        setOpen(undefined);
        trigger.current?.focus({ preventScroll: true });
    }
    const root = usePanelEscape<HTMLElement>(panel ? close : undefined);
    return (
        <section
            ref={root}
            aria-label="Conversation work"
            data-chat-work=""
            data-panel={panel}
            className="min-w-0 rounded-xl bg-white/3 p-1 ring-1 ring-white/8 ring-inset"
        >
            <LiveChatActivity
                conversationId={id}
                run={run}
                display={display}
                panels={panels}
                steps={{ ...steps, onDiscuss }}
            />
            {display.showFiles && (
                <ChatChanges conversationId={id} active={active} panels={panels} />
            )}
            {display.showFiles && hasGit && (
                <GitShortcut
                    conversation={id}
                    active={active}
                    expanded={gitOpen}
                    onOpen={(button) => {
                        setOpen(undefined);
                        onGit(button);
                    }}
                />
            )}
        </section>
    );
}
