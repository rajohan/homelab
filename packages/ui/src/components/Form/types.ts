import type { ComponentType } from "react";

export interface FieldDefinition {
    readonly name: string;
    readonly label: string;
    readonly placeholder?: string;
    readonly type?: "email" | "password" | "text";
    /** Let the form that needs a specialized control supply it. */
    readonly control?: ComponentType<{
        readonly label: string;
        readonly value: string;
        readonly error: string | undefined;
        readonly disabled: boolean;
        readonly onChange: (value: string) => void;
    }>;
    readonly autoComplete?: string;
    readonly minimum?: number;
    readonly maximum?: number;
    readonly initial?: string;
    readonly validate?: (value: string) => string | undefined;
}
export type FormValues = Readonly<Record<string, string>>;

export type FormErrors = Readonly<Record<string, string | undefined>>;
