import { Check, CircleX } from "lucide-react";
import { type ReactNode, useId, useLayoutEffect, useRef, useState } from "react";

import { ErrorNotice } from "../Alert/ErrorNotice";
import { ActionGroup } from "../Button/ActionGroup";
import { Button } from "../Button/Button";
import type { ButtonVariant } from "../Button/buttonStyles";
import { Form } from "../Form/Form";
import { Modal } from "./Modal";

/**
 * Confirm an action with explicit cancel/submit controls and operation-local feedback.
 * @returns The focus-managed confirmation dialog.
 */
export function ConfirmDialog({
    title,
    description,
    onClose,
    onConfirm,
    confirmLabel = "Confirm",
    variant = "danger",
    children,
    confirmDisabled = false,
    size = "md",
}: {
    title: string;
    description: string;
    onClose: () => void;
    onConfirm: () => Promise<void>;
    confirmLabel?: string;
    variant?: ButtonVariant;
    children?: ReactNode;
    confirmDisabled?: boolean;
    size?: "md" | "wide";
}) {
    const formId = useId();
    const [pending, setPending] = useState(false);
    const [failure, setFailure] = useState<{ error: unknown }>();
    const feedback = useRef<HTMLDivElement>(null);
    useLayoutEffect(() => {
        if (!failure) return;
        feedback.current?.focus({ preventScroll: true });
        feedback.current?.scrollIntoView({ block: "nearest" });
    }, [failure]);
    return (
        <Modal
            title={title}
            description={description}
            onClose={onClose}
            dismissible={!pending}
            size={size}
            footer={
                <ActionGroup>
                    <Button
                        icon={CircleX}
                        variant="secondary"
                        onClick={onClose}
                        disabled={pending}
                        data-autofocus
                    >
                        Cancel
                    </Button>
                    <Button
                        icon={Check}
                        type="submit"
                        form={formId}
                        variant={variant}
                        busy={pending}
                        disabled={confirmDisabled}
                    >
                        {confirmLabel}
                    </Button>
                </ActionGroup>
            }
        >
            <Form
                id={formId}
                className="space-y-4"
                onSubmit={async () => {
                    if (pending || confirmDisabled) return;
                    setPending(true);
                    setFailure(undefined);
                    try {
                        await onConfirm();
                    } catch (error) {
                        setFailure({ error });
                    } finally {
                        setPending(false);
                    }
                }}
            >
                {children}
                {failure && (
                    <div ref={feedback} tabIndex={-1} className="scroll-my-2 rounded-lg">
                        <ErrorNotice error={failure.error} />
                    </div>
                )}
            </Form>
        </Modal>
    );
}
