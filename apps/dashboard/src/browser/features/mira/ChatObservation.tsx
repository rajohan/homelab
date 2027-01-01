import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import { ArrowUpRight, Globe, Maximize2, Minimize2, Monitor } from "lucide-react";
import { useEffect, useState } from "react";

import { imageSource } from "./readFilePreview";

type Observation = HttpContracts["chatObservation"]["input"];
type Frame = { readonly revision: string; readonly src: string };
const route = httpOperations.chatObservation;

async function latest(
    request: Observation,
    previous: Frame | undefined,
    signal: AbortSignal
) {
    const response = await fetch(route.path, {
        method: route.method,
        headers: { "Content-Type": "application/json", "X-Homelab-Passive": "1" },
        credentials: "same-origin",
        redirect: "error",
        cache: "no-store",
        body: JSON.stringify({ ...request, known: previous?.revision }),
        signal,
    });
    if (response.status === 202) return previous;
    const revision = response.headers.get(route.revisionHeader);
    const mime = response.headers.get("content-type");
    if (
        response.status !== 200 ||
        !revision ||
        (mime !== "image/png" && mime !== "image/jpeg")
    )
        return;
    return { revision, src: await imageSource(response, signal) };
}

/** Display only the last observation delivered to this run. No capture, controller or query cache.
 * @param props - The active run and access, keyed by both, and an optional browser opener.
 * @returns An expandable PC image or a shortcut to the current browser session.
 */
export function ChatObservation({
    conversationId,
    runId,
    accessId,
    onOpen,
}: {
    readonly conversationId: string;
    readonly runId: string;
    readonly accessId: string;
    readonly onOpen?: () => void;
}) {
    const source = onOpen ? "browser" : "computer";
    const [expanded, setExpanded] = useState(false);
    const [picture, setPicture] = useState<Frame>();
    useEffect(() => {
        const lifetime = new AbortController();
        let previous: Frame | undefined;
        let timer: ReturnType<typeof setTimeout> | undefined;
        async function poll() {
            const signal = AbortSignal.any([lifetime.signal, AbortSignal.timeout(5000)]);
            try {
                previous = await latest(
                    { source, conversationId, runId, accessId, expanded },
                    previous,
                    signal
                );
            } catch {
                previous = undefined;
            }
            if (lifetime.signal.aborted) return;
            setPicture(previous);
            if (!previous && expanded) setExpanded(false);
            timer = setTimeout(() => void poll(), 1800);
        }
        void poll();
        return () => {
            lifetime.abort();
            clearTimeout(timer);
        };
    }, [source, conversationId, runId, accessId, expanded]);
    if (!picture) return null;
    const zoom = expanded ? "Shrink PC preview" : "Expand PC preview";
    const ZoomIcon = expanded ? Minimize2 : Maximize2;
    const label = onOpen ? "Open browser" : zoom;
    const Source = onOpen ? Globe : Monitor;
    const Action = onOpen ? ArrowUpRight : ZoomIcon;

    return (
        <button
            type="button"
            data-observation={source}
            className={`group/look relative cursor-pointer overflow-hidden rounded-lg bg-black after:pointer-events-none after:absolute after:inset-0 after:rounded-[inherit] after:ring-1 after:ring-white/15 after:ring-inset hover:after:ring-accent-300/80 focus-visible:outline-2 focus-visible:outline-accent-300 ${expanded ? "w-full" : "aspect-video w-32 max-w-[48%]"}`}
            aria-label={label}
            title={label}
            aria-expanded={onOpen ? undefined : expanded}
            onClick={onOpen ?? (() => setExpanded(!expanded))}
        >
            <img
                src={picture.src}
                className={
                    expanded
                        ? "max-h-[45dvh] w-full object-contain"
                        : "size-full object-contain"
                }
                draggable={false}
                alt=""
            />
            <span
                aria-hidden="true"
                className="absolute inset-x-0 bottom-0 flex items-center gap-1.5 bg-linear-to-t from-black/95 via-black/75 to-transparent px-2 pt-4 pb-1.5 text-xs font-medium text-white"
            >
                <Source size={13} />
                {onOpen ? "Browser" : "PC"}
                <Action
                    size={13}
                    className="ms-auto motion-safe:transition-transform motion-safe:group-hover/look:scale-110"
                />
            </span>
        </button>
    );
}
