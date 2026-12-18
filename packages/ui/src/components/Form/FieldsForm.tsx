import { Check, CircleX } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

import { ErrorNotice } from "../Alert/ErrorNotice";
import { ActionGroup } from "../Button/ActionGroup";
import { Button } from "../Button/Button";
import { Input } from "../Input/Input";
import { Form } from "./Form";
import { FormField } from "./FormField";
import type { FieldDefinition, FormErrors, FormValues } from "./types";
import { validateFields } from "./validation";

/**
 * Render declarative fields with live validation and action-local submission feedback.
 * @returns The component's rendered content for its current state.
 */
export function FieldsForm({
    fields,
    children,
    submitLabel,
    submitVariant = "primary",
    onSubmit,
    onSubmittingChange,
    validate,
    isSubmitDisabled,
    onCancel,
    cancelLabel = "Cancel",
}: {
    fields: readonly FieldDefinition[];
    children?: ReactNode;
    submitLabel: string;
    submitVariant?: "primary" | "danger";
    onSubmit: (values: FormValues) => Promise<void>;
    onSubmittingChange?: ((pending: boolean) => void) | undefined;
    validate?: (values: FormValues) => FormErrors;
    isSubmitDisabled?: (values: FormValues) => boolean;
    onCancel?: (() => void) | undefined;
    cancelLabel?: string;
}) {
    const [error, setError] = useState<unknown>();
    const [edits, setEdits] = useState<FormValues>({});
    const [attempted, setAttempted] = useState(false);
    const [submitting, setSubmitting] = useState(false);
    const active = useRef(false);
    const values: FormValues = Object.fromEntries(
        fields.map(({ name, initial }) => [name, edits[name] ?? initial ?? ""])
    );
    // Moving focus through a password manager must not expose unrelated errors.
    const errors = validateFields(
        fields,
        values,
        validate,
        attempted ? undefined : new Set(Object.keys(edits))
    )?.fields;
    function edit(name: string, value: string) {
        setError(undefined);
        setEdits((current) => ({ ...current, [name]: value }));
    }
    async function submit() {
        if (active.current) return;
        setAttempted(true);
        if (validateFields(fields, values, validate) || isSubmitDisabled?.(values))
            return;
        active.current = true;
        setError(undefined);
        setSubmitting(true);
        try {
            onSubmittingChange?.(true);
            await onSubmit(values);
            setEdits({});
            setAttempted(false);
        } catch (error) {
            setError(error);
        } finally {
            active.current = false;
            setSubmitting(false);
            onSubmittingChange?.(false);
        }
    }
    return (
        <Form onSubmit={submit} className="flex flex-col gap-4">
            {fields.map(
                ({
                    name,
                    label,
                    control: Control,
                    type,
                    autoComplete,
                    placeholder,
                    minimum,
                    maximum,
                }) =>
                    Control ? (
                        <Control
                            key={name}
                            label={label}
                            value={values[name] ?? ""}
                            error={errors?.[name]}
                            disabled={submitting}
                            onChange={(value) => edit(name, value)}
                        />
                    ) : (
                        <FormField
                            key={name}
                            label={label}
                            error={errors?.[name]}
                            disabled={submitting}
                        >
                            <Input
                                name={name}
                                type={type ?? "text"}
                                autoComplete={autoComplete}
                                placeholder={placeholder}
                                value={values[name] ?? ""}
                                onBlur={(event) => {
                                    if (event.currentTarget.value !== values[name])
                                        edit(name, event.currentTarget.value);
                                }}
                                onChange={(event) =>
                                    edit(name, event.currentTarget.value)
                                }
                                required
                                minLength={minimum ?? 1}
                                maxLength={maximum ?? 256}
                            />
                        </FormField>
                    )
            )}
            {children && (
                <fieldset className="min-w-0" disabled={submitting}>
                    {children}
                </fieldset>
            )}
            {error !== undefined && <ErrorNotice error={error} />}
            <ActionGroup>
                {onCancel && (
                    <Button
                        icon={CircleX}
                        variant="secondary"
                        disabled={submitting}
                        onClick={onCancel}
                    >
                        {cancelLabel}
                    </Button>
                )}
                <Button
                    icon={Check}
                    type="submit"
                    variant={submitVariant}
                    busy={submitting}
                    disabled={errors !== undefined || isSubmitDisabled?.(values)}
                    fullWidth={onCancel === undefined}
                >
                    {submitLabel}
                </Button>
            </ActionGroup>
        </Form>
    );
}
