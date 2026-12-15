import { type ComponentProps, useContext } from "react";

import { cn } from "../../lib/classNames";
import {
    FormFieldInvalidContext,
    FormFieldLabelContext,
} from "../../lib/formFieldContext";
import { inputStyles } from "./inputStyles";

/**
 * A label-independent input; callers supply a visible label or an accessible name.
 * @returns A styled native input.
 */
export function Input({
    className,
    disabled,
    ref = null,
    invalid,
    type = "text",
    ...props
}: Omit<ComponentProps<"input">, "autoFocus"> & { readonly invalid?: boolean }) {
    const field = useContext(FormFieldLabelContext);
    const inheritedInvalid = useContext(FormFieldInvalidContext);
    return (
        <input
            {...props}
            id={props.id ?? field?.id}
            aria-describedby={props["aria-describedby"] ?? field?.describedBy}
            disabled={disabled ?? field?.disabled}
            aria-invalid={
                invalid ??
                (props["aria-invalid"] === true ||
                    props["aria-invalid"] === "true" ||
                    inheritedInvalid)
            }
            ref={ref}
            type={type}
            className={cn(inputStyles, "block", className)}
        />
    );
}
