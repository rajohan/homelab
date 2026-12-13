import type { ReactNode } from "react";

import { Notice } from "./Notice";

/**
 * Present success feedback in a polite live output region near its action.
 * @returns The component's rendered content for its current state.
 */
export function SuccessNotice({ children }: { readonly children: ReactNode }) {
    return <Notice tone="positive">{children}</Notice>;
}
