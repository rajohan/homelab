import { autoUpdate, flip, offset, shift } from "@floating-ui/react";

export const referenceCardPosition = {
    placement: "top-start" as const,
    strategy: "fixed" as const,
    whileElementsMounted: autoUpdate,
    middleware: [offset(6), flip(), shift({ padding: 10 })],
};
