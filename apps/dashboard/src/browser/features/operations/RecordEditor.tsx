import { ConfirmDialog, Inspector } from "@homelab/ui";
import { useBlocker } from "@tanstack/react-router";
import {
    BookOpen,
    Bot,
    Brain,
    Cable,
    CalendarClock,
    CalendarDays,
    GitFork,
    Hash,
    ListTodo,
    MailCheck,
    Pause,
    PenLine,
    Reply,
    Save,
    Settings2,
    Wrench,
} from "lucide-react";
import { type ReactNode, useId, useRef, useState } from "react";

import { EditorActions } from "./EditorActions";

const editors = {
    message: { icon: PenLine, returnTo: "Mail" },
    reply: { icon: Reply, returnTo: "Mail" },
    "model selection": { icon: Bot, returnTo: "team" },
    memory: { icon: Brain, returnTo: "memory" },
    page: { icon: BookOpen, returnTo: "knowledge" },
    channel: { icon: Hash, returnTo: "chat history" },
    chat: { icon: Settings2, returnTo: "chat" },
    pause: { icon: Pause, returnTo: "schedules" },
    schedule: { icon: CalendarClock, returnTo: "schedules" },
    "deployment policy": { icon: Settings2, returnTo: "releases" },
    event: { icon: CalendarDays, returnTo: "calendar" },
    window: { icon: Wrench, returnTo: "maintenance windows" },
    task: { icon: ListTodo, returnTo: "tasks" },
    agent: { icon: Bot, returnTo: "team" },
    flow: { icon: GitFork, returnTo: "team" },
    automation: { icon: CalendarClock, returnTo: "automations" },
    "API account": { icon: Cable, returnTo: "connections" },
    "Mira access": { icon: Bot, returnTo: "automations" },
} as const;

/** Share the inspector footer, keyboard submission and guarded dismissal across dashboard editors.
 * @param props - Editor identity, latest mutation state and a draft comparison for safe selection and dismissal.
 * @returns A form whose fields scroll independently of the actions and any save error.
 */
export function RecordEditor({
    kind,
    editing,
    title,
    description,
    triggerId,
    returnTo = editors[kind].returnTo,
    deleteAction,
    accessory,
    submitLabel = "Save " + kind,
    dirty,
    pending,
    invalid,
    error,
    onClose,
    onSave,
    onReview,
    children,
}: {
    readonly kind: keyof typeof editors;
    readonly editing: boolean;
    readonly title?: string;
    readonly description?: string;
    readonly triggerId?: string | undefined;
    readonly returnTo?: string;
    readonly deleteAction?: { label: string; onClick: () => void } | undefined;
    readonly accessory?: ReactNode;
    readonly submitLabel?: string;
    readonly dirty: boolean;
    readonly pending: boolean;
    readonly invalid: boolean;
    readonly error: Error | null;
    readonly onClose: () => void;
    readonly children: ReactNode;
} & (
    | {
          /** A final time-sensitive check may keep the form open without a request. */
          readonly onSave: () => Promise<unknown> | undefined;
          readonly onReview?: never;
      }
    | {
          /** A successful preparation replaces this form with a separate review. */
          readonly onReview: () => Promise<unknown>;
          readonly onSave?: never;
      }
)) {
    const form = useId();
    const finishing = useRef(false);
    const [discarding, setDiscarding] = useState(false);
    // A sidebar link can change the route even when the source list is
    // protected. Let the same confirmation handle that choice and local exit.
    const navigation = useBlocker({
        disabled: !dirty || pending,
        enableBeforeUnload: false,
        shouldBlockFn: () => !finishing.current,
        withResolver: true,
    });
    const leaving = navigation.status === "blocked";
    const dismiss = () => {
        if (pending || finishing.current || discarding || leaving) return;
        if (dirty) setDiscarding(true);
        else onClose();
    };
    return (
        <>
            <Inspector
                editor
                allowSelection={editing && !dirty && !pending && !discarding}
                triggerId={triggerId}
                description={description}
                returnTo={returnTo}
                icon={editors[kind].icon}
                title={title ?? (editing ? "Edit " : "New ") + kind}
                titleAccessory={accessory}
                onClose={dismiss}
                dismissible={!pending && !discarding}
                footer={
                    <EditorActions
                        label={onReview ? "Review" : submitLabel}
                        icon={onReview ? MailCheck : Save}
                        deleteAction={deleteAction}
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
                        if (pending || finishing.current || discarding || invalid) return;
                        // Saving a local chat draft can navigate synchronously.
                        finishing.current = true;
                        const operation = (onReview ?? onSave)();
                        if (!operation) {
                            finishing.current = false;
                            return;
                        }
                        void operation.then(onReview ? undefined : onClose).catch(() => {
                            finishing.current = false;
                        });
                    }}
                >
                    {children}
                </form>
            </Inspector>
            {(discarding || leaving) && (
                <ConfirmDialog
                    title="Discard changes?"
                    description={`Your changes to this ${kind} have not been saved.`}
                    confirmLabel="Discard"
                    onClose={leaving ? navigation.reset : () => setDiscarding(false)}
                    onConfirm={() => {
                        if (leaving) {
                            navigation.proceed();
                            return;
                        }
                        // Release the modal before the inspector restores the originating row.
                        finishing.current = true;
                        setDiscarding(false);
                        requestAnimationFrame(onClose);
                    }}
                />
            )}
        </>
    );
}
