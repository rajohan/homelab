import { ChevronDown } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { BreakableName } from "./BreakableName";

/** Keep a long record name readable without permanently displacing the details.
 * @returns The full name and a keyboard and touch disclosure only when it overflows.
 */
export function InspectorTitle({ title }: { readonly title: string }) {
    const label = useRef<HTMLSpanElement>(null);
    const [clipped, setClipped] = useState(false);
    const [open, setOpen] = useState(false);
    useLayoutEffect(() => {
        const node = label.current;
        if (!node || open) return;
        const measure = () => setClipped(node.scrollHeight > node.clientHeight + 1);
        const observer = new ResizeObserver(measure);
        observer.observe(node);
        measure();
        return () => observer.disconnect();
    }, [title, open]);
    return (
        <>
            <span ref={label} className={open ? "block" : "line-clamp-2"}>
                <BreakableName>{title}</BreakableName>
            </span>
            {clipped && (
                <button
                    type="button"
                    aria-expanded={open}
                    aria-label={open ? "Collapse title" : "Show full title"}
                    onClick={() => setOpen(!open)}
                    className={`absolute flex cursor-pointer justify-end rounded text-primary-400 hover:text-accent-300 focus-visible:outline-2 focus-visible:outline-accent-300 ${open ? "inset-e-0 top-0 h-11 w-6 items-start" : "inset-0 items-end"}`}
                >
                    <ChevronDown
                        size={16}
                        aria-hidden="true"
                        className={open ? "rotate-180" : ""}
                    />
                </button>
            )}
        </>
    );
}
