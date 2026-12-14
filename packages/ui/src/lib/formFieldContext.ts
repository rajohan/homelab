import { createContext } from "react";

export const FormFieldInvalidContext = createContext(false);

/** A labelled field already contributes its name through Headless UI. */
export const FormFieldLabelContext = createContext(false);
