import { type ReactNode, useContext, useId } from "react";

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
    controlId,
    children,
    description,
    error,
    disabled,
    className,
}: {
    readonly controlId?: string;
    readonly label: ReactNode;
    readonly children: ReactNode;
    readonly description?: ReactNode;
    readonly error?: string | undefined;
    readonly disabled?: boolean;
    readonly className?: string;
}) {
    const generated = useId();
    const id = controlId ?? generated;
    const describedBy =
        [description && id + "-hint", error !== undefined && id + "-error"]
            .filter(Boolean)
            .join(" ") || undefined;
    const inheritedInvalid = useContext(FormFieldInvalidContext);
    return (
        <div className={className}>
            <label htmlFor={id} className={fieldLabelStyles}>
                {label}
            </label>
            <FormFieldInvalidContext value={error !== undefined || inheritedInvalid}>
                <FormFieldLabelContext value={{ id, describedBy, disabled }}>
                    {children}
                </FormFieldLabelContext>
            </FormFieldInvalidContext>
            {description && (
                <p
                    id={id + "-hint"}
                    className="mt-1.5 text-xs leading-5 text-primary-400"
                >
                    {description}
                </p>
            )}
            {error !== undefined && (
                <p
                    id={id + "-error"}
                    role="alert"
                    className="mt-1.5 text-sm text-red-300"
                >
                    {error}
                </p>
            )}
        </div>
    );
}
