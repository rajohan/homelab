import { useLayoutEffect, useRef, useState } from "react";

import { cn } from "../../lib/classNames";

/** Fit a path on one line, giving the filename first claim on the available space.
 * @returns A filename with a collapsible directory prefix and the full path on hover.
 */
export function CompactFilePath({
    path,
    className,
    detail,
}: {
    readonly path: string;
    readonly className?: string;
    readonly detail?: string;
}) {
    const directoryEnd = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\")) + 1;
    const directory = path.slice(0, directoryEnd);
    const segments = directory.match(/[^/\\]*[/\\]/gu) ?? [];
    const box = useRef<HTMLSpanElement>(null);
    const measure = useRef<HTMLSpanElement>(null);
    const end = useRef<HTMLSpanElement>(null);
    const [suffix, setSuffix] = useState<string | null>(null);

    useLayoutEffect(() => {
        const container = box.current;
        const ruler = measure.current;
        const filename = end.current;
        if (!container || !ruler || !filename) return;
        const fit = () => {
            const width =
                container.getBoundingClientRect().width -
                filename.getBoundingClientRect().width;
            const natural = ruler.getBoundingClientRect();
            if (natural.width <= width) {
                setSuffix(null);
                return;
            }
            const marker = ruler.firstElementChild!;
            const remaining = width - marker.getBoundingClientRect().width;
            let tail = "";
            for (const part of [...ruler.children].slice(1).toReversed()) {
                if (natural.right - part.getBoundingClientRect().left > remaining) break;
                tail = part.textContent + tail;
            }
            setSuffix(remaining >= 0 ? marker.textContent + tail : "");
        };
        fit();
        const observer = new ResizeObserver(fit);
        observer.observe(container);
        observer.observe(ruler);
        observer.observe(filename);
        return () => observer.disconnect();
    }, [directory]);

    return (
        <span
            ref={box}
            title={path}
            dir="ltr"
            className={cn(
                "relative inline-flex w-full min-w-0 items-baseline whitespace-nowrap",
                className
            )}
        >
            {directory && (
                <>
                    <span
                        aria-hidden="true"
                        className="pointer-events-none invisible absolute inset-0 overflow-hidden"
                    >
                        <span ref={measure} className="inline-flex w-max">
                            <span className="absolute">…{directory.at(-1)}</span>
                            {segments.map((part, index) => (
                                <span key={index}>{part}</span>
                            ))}
                        </span>
                    </span>
                    <span className="min-w-0 overflow-hidden text-primary-400">
                        {suffix ?? directory}
                    </span>
                </>
            )}
            <span
                ref={end}
                className="inline-flex max-w-full shrink-0 items-baseline gap-2"
            >
                <bdi dir="auto" className="min-w-0 scrollbar-none overflow-x-auto">
                    {path.slice(directoryEnd)}
                </bdi>
                {detail && (
                    <span className="shrink-0 text-xs font-normal text-primary-400">
                        {detail}
                    </span>
                )}
            </span>
        </span>
    );
}
