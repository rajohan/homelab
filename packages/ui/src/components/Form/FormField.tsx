import { Description, Field, Label } from "@headlessui/react";
import { type ReactNode, useContext } from "react";

import {
    FormFieldInvalidContext,
    FormFieldLabelContext,
} from "../../lib/formFieldContext";
import { fieldLabelStyles } from "./fieldLabelStyles";

/**
 * Associate a field label, description and validation feedback with its child control.
 * @returns The component's rendered content for its current state.
 */
export function FormField({
    label,
    children,
    description,
    error,
    disabled,
    className,
}: {
    readonly label: ReactNode;
    readonly children: ReactNode;
    readonly description?: ReactNode;
    readonly error?: string | undefined;
    readonly disabled?: boolean;
    readonly className?: string;
}) {
    const inheritedInvalid = useContext(FormFieldInvalidContext);
    return (
        <Field {...(disabled === undefined ? {} : { disabled })} className={className}>
            <Label className={fieldLabelStyles}>{label}</Label>
            <FormFieldInvalidContext value={error !== undefined || inheritedInvalid}>
                <FormFieldLabelContext value={Boolean(label)}>
                    {children}
                </FormFieldLabelContext>
            </FormFieldInvalidContext>
            {description && (
                <Description className="mt-1.5 text-xs leading-5 text-primary-400">
                    {description}
                </Description>
            )}
            {error !== undefined && (
                <Description className="mt-1.5 text-sm text-red-300">{error}</Description>
            )}
        </Field>
    );
}
