import { ActionGroup, Button, ErrorNotice, RecordActions } from "@homelab/ui";
import { CircleX, type LucideIcon, Save } from "lucide-react";
import { useLayoutEffect, useRef } from "react";

/** Keep the result of a failed save and the retry controls in view together.
 * @returns Submission and cancellation controls at the end of an editor form.
 */
export function EditorActions({
    label,
    icon = Save,
    form,
    onClose,
    pending,
    disabled,
    error,
    deleteAction,
}: {
    readonly label: string;
    readonly icon?: LucideIcon;
    /** ID of the form when its controls live in a separate footer. */
    readonly form?: string;
    readonly onClose: () => void;
    readonly pending: boolean;
    readonly disabled: boolean;
    readonly error: Error | null;
    readonly deleteAction?: { label: string; onClick: () => void } | undefined;
}) {
    const area = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        const node = area.current;
        if (!node || !error) return;
        // Disabling the submit button can leave keyboard focus on the document.
        const focus = node.ownerDocument.activeElement;
        if (
            focus === node.ownerDocument.body ||
            focus === node.closest('dialog[open], [role="dialog"]') ||
            node.contains(focus)
        ) {
            node.focus({ preventScroll: true });
        } else if (focus?.closest("form") === node.closest("form")) {
            return;
        }
        node.scrollIntoView({ block: "nearest" });
    }, [error]);
    const controls = (
        <>
            <Button
                className="@max-[17rem]/record:w-11"
                title="Cancel"
                icon={CircleX}
                variant="secondary"
                disabled={pending}
                onClick={onClose}
            >
                <span className="@max-[17rem]/record:sr-only">Cancel</span>
            </Button>
            <Button
                form={form}
                icon={icon}
                type="submit"
                busy={pending}
                disabled={disabled}
            >
                {label}
            </Button>
        </>
    );
    return (
        <div
            ref={area}
            tabIndex={-1}
            className="min-w-0 scroll-my-3 space-y-3 rounded-lg focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-300"
        >
            {error && <ErrorNotice error={error} />}
            {deleteAction ? (
                <RecordActions
                    deleteLabel={deleteAction.label}
                    onDelete={deleteAction.onClick}
                    deleteDisabled={pending}
                >
                    {controls}
                </RecordActions>
            ) : (
                <ActionGroup>{controls}</ActionGroup>
            )}
        </div>
    );
}
