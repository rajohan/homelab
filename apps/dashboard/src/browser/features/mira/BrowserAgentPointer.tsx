import { MousePointer2 } from "lucide-react";
import { useEffect, useState } from "react";

import type { BrowserStreamStatus } from "./browserStream";

/** Show where Mira last pointed on the page, for a few seconds after each action.
 * @returns A labelled pointer over the picture, or nothing once it has gone quiet.
 */
export function BrowserAgentPointer({
    agent,
    width,
    height,
}: {
    readonly agent: BrowserStreamStatus["agent"];
    readonly width: number;
    readonly height: number;
}) {
    const [quiet, setQuiet] = useState<number | null>(null);
    const serial = agent?.serial;
    useEffect(() => {
        if (serial === undefined) return;
        const timer = setTimeout(() => setQuiet(serial), 6000);
        return () => clearTimeout(timer);
    }, [serial]);
    if (!agent || quiet === agent.serial) return null;
    return (
        <div
            aria-hidden="true"
            className="pointer-events-none absolute z-10 flex items-start gap-1 transition-[left,top] duration-200 ease-out"
            style={{
                left: `${(agent.x / width) * 100}%`,
                top: `${(agent.y / height) * 100}%`,
            }}
        >
            <MousePointer2
                size={18}
                className="fill-accent-400 text-primary-950 drop-shadow"
            />
            <span className="mt-3 rounded bg-accent-400 px-1.5 py-0.5 text-xs font-medium text-primary-950 shadow">
                Mira
            </span>
        </div>
    );
}
