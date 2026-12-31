import { useEffect, useRef } from "react";

import type { LiveCall } from "./liveCall";

// The center bar is the current level, outer bars show the preceding samples.
const positions = [2, 1, 0, 1, 2];

/** Animate only the five bars. Respect reduced motion and leave the timeline at rest.
 * @returns A volume meter for either the corner button or the full call.
 */
export function CallWave({ call }: { readonly call: LiveCall }) {
    const wave = useRef<HTMLSpanElement>(null);
    useEffect(() => {
        const element = wave.current;
        if (!element) return;
        const reduced = matchMedia("(prefers-reduced-motion: reduce)");
        const bars = [...element.querySelectorAll("span")];
        const recent = [0, 0, 0];
        let frame = 0;
        let last = 0;
        const draw = (now: number) => {
            if (now - last >= 65) {
                last = now;
                recent.unshift(call.level());
                recent.pop();
                for (const [i, bar] of bars.entries()) {
                    const level = recent[positions[i]!]!;
                    bar.style.transform = "scaleY(" + (0.22 + level * 0.78) + ")";
                }
            }
            frame = requestAnimationFrame(draw);
        };
        function motion() {
            cancelAnimationFrame(frame);
            if (reduced.matches) {
                for (const bar of bars) bar.style.removeProperty("transform");
            } else frame = requestAnimationFrame(draw);
        }
        motion();
        reduced.addEventListener("change", motion);
        return () => {
            cancelAnimationFrame(frame);
            reduced.removeEventListener("change", motion);
        };
    }, [call]);
    return (
        <span ref={wave} className="mira-wave" aria-hidden="true">
            <span />
            <span />
            <span />
            <span />
            <span />
        </span>
    );
}
