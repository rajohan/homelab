import { IconButton } from "@homelab/ui";
import { Maximize2, Minimize2, SwitchCamera } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { Sharing } from "./callMedia";
import type { LiveCall } from "./liveCall";

/** Preview the exact stream already being sent to the call, never a second capture.
 * @returns The local camera or screen with a camera flip control when applicable.
 */
export function CallVideoPreview({
    call,
    sharing,
    compact,
}: {
    readonly call: LiveCall;
    readonly sharing: Sharing;
    readonly compact: boolean;
}) {
    const video = useRef<HTMLVideoElement>(null);
    const [expanded, setExpanded] = useState(false);
    const Resize = expanded ? Minimize2 : Maximize2;
    const camera = sharing.source === "camera";
    useEffect(() => {
        const media = video.current;
        if (!media) return;
        media.srcObject = sharing.stream;
        void media.play().catch(() => {});
        return () => {
            media.srcObject = null;
        };
    }, [sharing]);
    return (
        <div
            className="mira-call-preview relative shrink-0 overflow-hidden rounded-lg bg-black"
            data-expanded={expanded || undefined}
        >
            <video
                ref={video}
                muted
                playsInline
                aria-label={camera ? "Camera preview" : "Shared screen preview"}
                className={`size-full object-contain ${camera && !sharing.rear ? "-scale-x-100" : ""}`}
            />
            {!compact && (
                <button
                    type="button"
                    className="absolute inset-0 flex cursor-pointer items-end justify-end p-1 text-white hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
                    aria-expanded={expanded}
                    aria-label={expanded ? "Shrink preview" : "Expand preview"}
                    onClick={() => setExpanded(!expanded)}
                >
                    <Resize
                        className="rounded bg-black/65 p-0.5"
                        size={18}
                        aria-hidden="true"
                    />
                </button>
            )}
            {camera && (
                <IconButton
                    variant="floating"
                    className="mira-camera-flip absolute bottom-1 left-1 size-9 rounded-full"
                    label="Switch camera"
                    icon={SwitchCamera}
                    onClick={() => call.share("camera", true)}
                />
            )}
        </div>
    );
}
