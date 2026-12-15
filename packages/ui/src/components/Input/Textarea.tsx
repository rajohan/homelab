import { type ComponentProps, useContext } from "react";

import { cn } from "../../lib/classNames";
import {
    FormFieldInvalidContext,
    FormFieldLabelContext,
} from "../../lib/formFieldContext";
import { fieldAppearance } from "./inputStyles";

/**
 * Render a multiline field with the same validation and appearance as shared inputs.
 * @returns An accessible textarea; callers provide a visible label or accessible name.
 */
export function Textarea({
    className,
    invalid,
    disabled,
    ref = null,
    ...props
}: Omit<ComponentProps<"textarea">, "autoFocus"> & { readonly invalid?: boolean }) {
    const field = useContext(FormFieldLabelContext);
    const inheritedInvalid = useContext(FormFieldInvalidContext);
    return (
        <textarea
            {...props}
            ref={ref}
            id={props.id ?? field?.id}
            aria-describedby={props["aria-describedby"] ?? field?.describedBy}
            disabled={disabled ?? field?.disabled}
            aria-invalid={invalid ?? inheritedInvalid}
            className={cn(fieldAppearance, "max-h-[40dvh] min-h-20 resize-y", className)}
        />
    );
}
