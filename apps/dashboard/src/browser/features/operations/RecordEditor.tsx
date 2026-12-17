import { ConfirmDialog, Inspector } from "@homelab/ui";
import { Bot, Cable, CalendarClock, GitFork } from "lucide-react";
import { type ReactNode, useId, useRef, useState } from "react";

import { EditorActions } from "./EditorActions";

const editors = {
    agent: { icon: Bot, returnTo: "team" },
    flow: { icon: GitFork, returnTo: "team" },
    automation: { icon: CalendarClock, returnTo: "automations" },
    "API account": { icon: Cable, returnTo: "connections" },
} as const;

/** Share the inspector footer, keyboard submission and guarded dismissal across dashboard editors.
 * @param props - Editor identity, latest mutation state and a draft comparison evaluated only on exit.
 * @returns A form whose fields scroll independently of the actions and any save error.
 */
export function RecordEditor({
    kind,
    editing,
    accessory,
    submitLabel = "Save " + kind,
    dirty,
    pending,
    invalid,
    error,
    onClose,
    onSave,
    children,
}: {
    readonly kind: keyof typeof editors;
    readonly editing: boolean;
    readonly accessory?: ReactNode;
    readonly submitLabel?: string;
    readonly dirty: () => boolean;
    readonly pending: boolean;
    readonly invalid: boolean;
    readonly error: Error | null;
    readonly onClose: () => void;
    readonly onSave: () => Promise<unknown>;
    readonly children: ReactNode;
}) {
    const form = useId();
    const saving = useRef(false);
    const [discarding, setDiscarding] = useState(false);
    const dismiss = () => {
        if (pending || saving.current || discarding) return;
        if (dirty()) setDiscarding(true);
        else onClose();
    };
    return (
        <>
            <Inspector
                editor
                returnTo={editors[kind].returnTo}
                icon={editors[kind].icon}
                title={(editing ? "Edit " : "New ") + kind}
                titleAccessory={accessory}
                onClose={dismiss}
                dismissible={!pending && !discarding}
                footer={
                    <EditorActions
                        label={submitLabel}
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
                    className="@container/record-editor flex min-w-0 flex-col gap-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        if (pending || saving.current || discarding || invalid) return;
                        saving.current = true;
                        void onSave()
                            .then(onClose)
                            .catch(() => {
                                saving.current = false;
                            });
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
