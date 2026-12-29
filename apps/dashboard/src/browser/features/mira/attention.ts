import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";

/** One action of an attention item. The last one is its main action. */
export interface AttentionAction {
    readonly label: string;
    readonly icon: LucideIcon;
    readonly variant?: "primary" | "secondary" | "ghost";
    readonly busy?: boolean;
    /** What a screen reader hears while the action is busy. */
    readonly busyLabel?: string;
    readonly disabled?: boolean;
    readonly onClick: () => void;
}

/** Something that needs the operator, shown in the attention slot on the composer. */
export interface AttentionItem {
    readonly id: string;
    /** Lower comes first; see {@link ATTENTION_PRIORITY}. */
    readonly priority: number;
    readonly title: string;
    /** One line that says what it is about, for the minimized slot. */
    readonly line: string;
    /** The asker's picture, or an icon in the item's tone. */
    readonly picture: ReactNode;
    /** Its details and any controls of its own, such as a question's answers. */
    readonly body?: ReactNode;
    readonly actions: readonly AttentionAction[];
    /** What the minimized slot's button says, when not its main action's label. */
    readonly open?: { readonly label: string; readonly icon: LucideIcon };
    /** Bring the item forward and open the slot, such as a sign-in just started. */
    readonly expand?: boolean;
}

/** The order of what needs the operator: what stops every message first. */
export const ATTENTION_PRIORITY = {
    offline: 10,
    signIn: 20,
    failed: 30,
    computer: 45,
    question: 50,
    approval: 60,
    reconnecting: 70,
} as const;
