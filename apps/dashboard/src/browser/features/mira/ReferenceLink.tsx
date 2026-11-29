import {
    safePolygon,
    useDismiss,
    useFloating,
    useFocus,
    useHover,
    useInteractions,
    useRole,
} from "@floating-ui/react";
import { Link } from "@tanstack/react-router";
import { type ReactNode, useState } from "react";

import { referenceCardPosition } from "./referenceCardPosition";
import { ReferencePreviewCard } from "./ReferencePreviewCard";

/** Open the linked view normally and fetch the preview only after mouse hover or keyboard focus.
 * @returns An in-app link and a viewport-bounded, dismissible preview.
 */
export function ReferenceLink({
    kind,
    value,
    children,
}: {
    kind: "task" | "day";
    value: string;
    children: ReactNode;
}) {
    const [open, setOpen] = useState(false);
    const [reference, setReference] = useState<HTMLAnchorElement | null>(null);
    const [floating, setFloating] = useState<HTMLDivElement | null>(null);
    const { context, floatingStyles } = useFloating({
        open,
        onOpenChange: setOpen,
        elements: { reference, floating },
        ...referenceCardPosition,
    });
    const { getReferenceProps, getFloatingProps } = useInteractions([
        useHover(context, {
            mouseOnly: true,
            delay: { open: 220, close: 80 },
            handleClose: safePolygon(),
        }),
        useFocus(context),
        useDismiss(context),
        useRole(context, { role: "tooltip" }),
    ]);
    const destination =
        kind === "task"
            ? { to: "/tasks" as const, search: { task: Number(value) } }
            : { to: "/calendar" as const, search: { day: value } };
    return (
        <>
            <Link {...destination} ref={setReference} {...getReferenceProps()}>
                {children}
            </Link>
            {open && (
                <ReferencePreviewCard
                    {...getFloatingProps()}
                    ref={setFloating}
                    style={floatingStyles}
                    anchor={reference}
                    kind={kind}
                    value={value}
                />
            )}
        </>
    );
}
