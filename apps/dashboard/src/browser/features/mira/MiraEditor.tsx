import { ConfirmDialog, Inspector } from "@homelab/ui";
import { Bot, CalendarClock, GitFork } from "lucide-react";
import { type ReactNode, useId, useState } from "react";

import { EditorActions } from "./EditorActions";

const icons = { agent: Bot, flow: GitFork, automation: CalendarClock };

/** Share the inspector footer, keyboard submission and guarded dismissal across Mira's editors.
 * @param props - Editor identity, latest mutation state and a draft comparison evaluated only on exit.
 * @returns A form whose fields scroll independently of the actions and any save error.
 */
export function MiraEditor({
    kind,
    editing,
    accessory,
    dirty,
    pending,
    invalid,
    error,
    onClose,
    onSave,
    children,
}: {
    readonly kind: keyof typeof icons;
    readonly editing: boolean;
    readonly accessory?: ReactNode;
    readonly dirty: () => boolean;
    readonly pending: boolean;
    readonly invalid: boolean;
    readonly error: Error | null;
    readonly onClose: () => void;
    readonly onSave: () => Promise<unknown>;
    readonly children: ReactNode;
}) {
    const form = useId();
    const [discarding, setDiscarding] = useState(false);
    const dismiss = () => {
        if (pending || discarding) return;
        if (dirty()) setDiscarding(true);
        else onClose();
    };
    return (
        <>
            <Inspector
                editor
                returnTo={kind === "automation" ? "automations" : "team"}
                icon={icons[kind]}
                title={(editing ? "Edit " : "New ") + kind}
                titleAccessory={accessory}
                onClose={dismiss}
                dismissible={!pending && !discarding}
                footer={
                    <EditorActions
                        label={"Save " + kind}
                        form={form}
                        onClose={dismiss}
                        pending={pending}
                        disabled={invalid}
                        error={error}
                    />
                }
            >
                <form
                    id={form}
                    inert={pending}
                    className="@container/mira-editor flex min-w-0 flex-col gap-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (pending || discarding || invalid) return;
                        void onSave()
                            .then(onClose)
                            .catch(() => {});
                    }}
                >
                    {children}
                </form>
            </Inspector>
            {discarding && (
                <ConfirmDialog
                    title="Discard changes?"
                    description={`Your changes to this ${kind} have not been saved.`}
                    confirmLabel="Discard"
                    onClose={() => setDiscarding(false)}
                    onConfirm={() => {
                        // Release the modal before the inspector restores the originating row.
                        setDiscarding(false);
                        requestAnimationFrame(onClose);
                    }}
                />
            )}
        </>
    );
}
