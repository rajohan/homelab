import { createContext } from "react";

export const FormFieldInvalidContext = createContext(false);

/** Associate each native control with its visible label, explanation and error. */
export const FormFieldLabelContext = createContext<
    | { id: string; describedBy: string | undefined; disabled: boolean | undefined }
    | undefined
>(undefined);
