import { EmptyState } from "@homelab/ui";
import { FileHeadphone, FilePlay } from "lucide-react";
import { useEffect, useRef, useState } from "react";

/** Play one authorized recording locally with native seeking and volume controls.
 * @param props - Display name and size-bounded bytes with the verified container type.
 * @returns A user-started player or a notice beside the original download.
 */
export function AttachmentMedia({
    name,
    blob,
}: {
    readonly name: string;
    readonly blob: Blob;
}) {
    const media = useRef<HTMLMediaElement>(null);
    const [failed, setFailed] = useState<Blob>();
    const audio = blob.type.startsWith("audio/");
    const Player = audio ? "audio" : "video";
    const unavailable = failed === blob;

    useEffect(() => {
        const element = media.current;
        if (!element || unavailable) return;
        const url = URL.createObjectURL(blob);
        const error = () => setFailed(blob);
        element.addEventListener("error", error);
        element.src = url;
        return () => {
            element.removeEventListener("error", error);
            element.pause();
            element.removeAttribute("src");
            element.load();
            URL.revokeObjectURL(url);
        };
    }, [blob, unavailable]);

    if (unavailable)
        return (
            <EmptyState
                compact
                icon={audio ? FileHeadphone : FilePlay}
                title="Playback unavailable"
                description="Download this file to open it in another player."
            />
        );
    return (
        <Player
            ref={(node) => {
                media.current = node;
            }}
            aria-label={name}
            controls
            playsInline
            preload="metadata"
            className={
                audio
                    ? "block w-full min-w-0 scheme-dark"
                    : "block max-h-[60dvh] w-full min-w-0 rounded-xl bg-black object-contain scheme-dark"
            }
        />
    );
}
