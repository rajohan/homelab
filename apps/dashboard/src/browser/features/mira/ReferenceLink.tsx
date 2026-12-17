import { Link } from "@tanstack/react-router";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";

import { useDetailLink } from "../../layout/detailLink";
import { ReferencePreviewCard } from "./ReferencePreviewCard";
import { useReferencePosition } from "./useReferencePosition";

/** Open tasks and dates in context and fetch the preview only after mouse hover or keyboard focus.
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
    const [phase, setPhase] = useState<"closed" | "waiting" | "open">("closed");
    const open = phase === "open";
    const active = phase !== "closed";
    const [reference, setReference] = useState<HTMLAnchorElement | null>(null);
    const [floating, setFloating] = useState<HTMLDivElement | null>(null);
    const id = useId();
    const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
    useReferencePosition(reference, floating, "link");
    function toggle(next: boolean, delay = 0) {
        clearTimeout(timer.current);
        if (next && open) return;
        const target = next ? "open" : "closed";
        if (delay && (open || next)) {
            if (!open) setPhase("waiting");
            timer.current = setTimeout(() => setPhase(target), delay);
        } else setPhase(target);
    }
    function leave() {
        if (!reference?.matches(":focus-visible")) toggle(false, 160);
    }
    useEffect(() => {
        if (!active) return;
        function close() {
            clearTimeout(timer.current);
            setPhase("closed");
        }
        function cancelHover(e: KeyboardEvent) {
            if (!e.isComposing) close();
        }
        function outside(e: PointerEvent) {
            if (e.target instanceof Node && !floating?.contains(e.target)) close();
        }
        if (!open) document.addEventListener("keydown", cancelHover, true);
        document.addEventListener("pointerdown", outside);
        return () => {
            clearTimeout(timer.current);
            document.removeEventListener("keydown", cancelHover, true);
            document.removeEventListener("pointerdown", outside);
        };
    }, [active, floating, open]);
    const detailLink = useDetailLink();
    const destination =
        kind === "task"
            ? detailLink({ kind: "task", id: Number(value) })
            : detailLink({ kind: "day", id: value });
    return (
        <>
            <Link
                {...destination}
                ref={setReference}
                aria-describedby={open ? id : undefined}
                onPointerEnter={(e) => {
                    if (e.pointerType === "mouse") toggle(true, 220);
                }}
                onPointerLeave={leave}
                onFocus={(e) => {
                    if (e.target.matches(":focus-visible")) toggle(true);
                }}
                onBlur={() => toggle(false)}
            >
                {children}
            </Link>
            {open && (
                <ReferencePreviewCard
                    role="tooltip"
                    id={id}
                    onPointerEnter={() => toggle(true)}
                    onPointerLeave={leave}
                    onDismiss={() => toggle(false)}
                    ref={setFloating}
                    anchor={reference}
                    kind={kind}
                    value={value}
                />
            )}
        </>
    );
}
