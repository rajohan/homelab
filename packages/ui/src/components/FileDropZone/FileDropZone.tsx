import { Upload } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";

import { cn } from "../../lib/classNames";

/**
 * Accept local file drops around ordinary controls without intercepting text drags.
 * @returns A bounded drop surface with a visible target while files are dragged over it.
 */
export function FileDropZone({
    children,
    disabled = false,
    onFiles,
    className,
    label = "Drop files to attach",
    paste = false,
}: {
    /** Render a custom drop cue or let the zone cover its children while dragging. */
    readonly children: ReactNode | ((dragging: boolean) => ReactNode);
    readonly disabled?: boolean;
    readonly onFiles: (files: File[]) => void;
    readonly className?: string;
    readonly label?: string;
    /** Accept an explicit file-only paste without interfering with rich text. */
    readonly paste?: boolean;
}) {
    const depth = useRef(0);
    const [dragging, setDragging] = useState(false);
    useEffect(() => {
        if (!dragging) return;
        function clear() {
            depth.current = 0;
            setDragging(false);
        }
        // Dropping outside the document or pressing Escape can omit dragleave.
        globalThis.addEventListener("dragend", clear);
        globalThis.addEventListener("blur", clear);
        globalThis.addEventListener("drop", clear);
        return () => {
            globalThis.removeEventListener("dragend", clear);
            globalThis.removeEventListener("blur", clear);
            globalThis.removeEventListener("drop", clear);
        };
    }, [dragging]);
    const active = dragging && !disabled;
    return (
        <div
            className={cn("relative min-w-0", className)}
            onPasteCapture={(event) => {
                if (
                    !paste ||
                    disabled ||
                    event.defaultPrevented ||
                    !(event.target instanceof Element) ||
                    !event.target.closest("[contenteditable=true],textarea")
                )
                    return;
                const { files, types } = event.clipboardData;
                if (
                    files.length === 0 ||
                    types.includes("text/plain") ||
                    types.includes("text/uri-list")
                )
                    return;
                event.preventDefault();
                event.stopPropagation();
                onFiles([...files]);
            }}
            onDragEnter={(event) => {
                if (!event.dataTransfer.types.includes("Files")) return;
                event.preventDefault();
                event.stopPropagation();
                if (!disabled) {
                    depth.current++;
                    setDragging(true);
                }
            }}
            onDragOver={(event) => {
                if (!event.dataTransfer.types.includes("Files")) return;
                event.preventDefault();
                event.stopPropagation();
                event.dataTransfer.dropEffect = disabled ? "none" : "copy";
            }}
            onDragLeave={(event) => {
                if (!depth.current) return;
                event.stopPropagation();
                depth.current = Math.max(0, depth.current - 1);
                if (depth.current === 0) setDragging(false);
            }}
            onDrop={(event) => {
                if (!event.dataTransfer.types.includes("Files")) return;
                event.preventDefault();
                event.stopPropagation();
                depth.current = 0;
                setDragging(false);
                const files = [...event.dataTransfer.files];
                if (!disabled && files.length > 0) onFiles(files);
            }}
        >
            {typeof children === "function" ? children(active) : children}
            {active && typeof children !== "function" && (
                <output className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center gap-2 rounded-xl border border-dashed border-accent-400 bg-primary-950/95 px-2 text-center text-sm font-medium text-primary-100 ring-4 ring-accent-400/12 ring-inset">
                    <Upload
                        size={18}
                        aria-hidden="true"
                        className="shrink-0 text-accent-300 motion-safe:animate-pulse"
                    />
                    <span className="min-w-0 wrap-anywhere">{label}</span>
                </output>
            )}
        </div>
    );
}
