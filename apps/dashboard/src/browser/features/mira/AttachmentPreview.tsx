import { describeFile } from "@homelab/contracts/files";
import {
    ActionGroup,
    buttonStyles,
    ErrorNotice,
    IconButton,
    Inspector,
    QueryStatus,
    RetryNotice,
    TextFilePreview,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, Download, RotateCw } from "lucide-react";
import {
    type ReactNode,
    useEffect,
    useEffectEvent,
    useLayoutEffect,
    useRef,
    useState,
} from "react";

import { AttachmentImage } from "./AttachmentImage";
import { AttachmentMedia } from "./AttachmentMedia";
import { fileUrl, type ReadableFile } from "./attachmentUrl";
import { ChatDiffPreview } from "./ChatDiffPreview";
import { isDrawing } from "./libraryFile";
import { OfficeDocument } from "./OfficeDocument";
import { PdfDocument } from "./PdfDocument";
import { readFilePreview } from "./readFilePreview";

/**
 * Show passive images and SVGs, paged PDFs and document text and tables.
 * Open audio and video in a player that waits for the user to start playback.
 * Groups of files can be browsed using the navigation
 * buttons and the left and right arrow keys.
 * @returns A safe preview and a direct authenticated download of the original file.
 */
export function AttachmentPreview({
    file,
    returnTo = "files",
    onClose,
    navigation,
    actions,
}: {
    readonly file: ReadableFile;
    readonly returnTo?: string;
    readonly onClose: () => void;
    /** The file's place in a list, and the steps to its neighbours when there are any. */
    readonly navigation?:
        | {
              readonly position: string;
              readonly triggerId?: string | undefined;
              readonly onPrevious?: (() => void) | undefined;
              readonly nextPending: boolean;
              readonly nextError: Error | null;
              readonly onNext?: (() => void) | undefined;
          }
        | undefined;
    /** Further actions beside Download, such as showing the file in its chat. */
    readonly actions?: ReactNode;
}) {
    const identity = fileUrl(file);
    const body = useRef<HTMLElement>(null);
    useLayoutEffect(() => {
        // Keep keyboard focus on an enabled arrow, or restore it to the
        // reader when stepping removes or disables the focused control.
        if (
            document.activeElement === document.body ||
            document.activeElement?.matches("button:disabled")
        )
            body.current?.focus({ preventScroll: true });
        body.current?.scrollTo(0, 0);
    }, [identity]);
    // Only stored files have byte-verified metadata. For mail, let the
    // server choose a representation during the first download.
    const stored = file.mail ? undefined : describeFile(file).kind;
    const nativePDF = stored === "pdf" && navigator.pdfViewerEnabled;
    const inspect =
        !!file.mail ||
        stored === "audio" ||
        stored === "video" ||
        (stored === "pdf" && !nativePDF);
    const first = useQuery({
        queryKey: [
            "operations",
            file.mail ? "mail" : "mira",
            "file-preview",
            file.mail,
            file.id,
        ],
        enabled: inspect,
        gcTime: 0,
        retry: false,
        staleTime: Infinity,
        queryFn: ({ signal }) =>
            readFilePreview(file, "inline", signal, stored === "pdf" ? 1 : undefined),
    });
    const detected = inspect ? first.data : undefined;
    const kind = detected?.kind ?? stored;
    const image = kind === "image" || (!file.mail && isDrawing(file));
    const pdf = kind === "pdf";
    const [textFile, setTextFile] = useState<string>();
    const asText = pdf && textFile === identity;
    const requestText = asText || (!inspect && !image && !pdf);
    const text = useQuery({
        queryKey: file.mail
            ? ["operations", "mail", "file-text", file.mail, file.id]
            : ["operations", "mira", "file-text", file.id],
        ...(file.mail && { gcTime: 0, retry: false }),
        enabled: requestText,
        queryFn: ({ signal }) => readFilePreview(file, "text", signal),
    });
    const preview = requestText ? text.data : detected;
    const mailMedia = pdf ? "application/pdf" : "text/plain";
    const doc = preview?.kind === "text" ? preview.content : undefined;
    const step = useEffectEvent((event: KeyboardEvent) => {
        const target = event.target;
        if (
            !(target instanceof HTMLElement) ||
            target.closest('[data-ui="inspector"]') !==
                body.current?.closest('[data-ui="inspector"]') ||
            event.defaultPrevented ||
            event.altKey ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey ||
            target.isContentEditable ||
            target.closest("audio,video") ||
            ["INPUT", "SELECT", "TEXTAREA"].includes(target.tagName)
        )
            return;
        let move: (() => void) | undefined;
        if (event.key === "ArrowLeft") move = navigation?.onPrevious;
        else if (event.key === "ArrowRight" && !navigation?.nextPending)
            move = navigation?.onNext;
        if (!move) return;
        // A focused wide diff, table or code sample owns both arrows, even at its edges.
        if (
            target.scrollWidth > target.clientWidth &&
            ["auto", "scroll"].includes(getComputedStyle(target).overflowX)
        )
            return;
        event.preventDefault();
        move();
    });
    const stepping = Boolean(navigation);
    useEffect(() => {
        if (!stepping) return;
        const listener = (event: KeyboardEvent) => step(event);
        document.addEventListener("keydown", listener);
        return () => document.removeEventListener("keydown", listener);
    }, [stepping]);
    const content = (
        <div key={identity} className="space-y-4">
            {navigation?.nextError && navigation.onNext && (
                <RetryNotice busy={navigation.nextPending} onRetry={navigation.onNext}>
                    <ErrorNotice source="Next file" error={navigation.nextError} />
                </RetryNotice>
            )}
            {pdf && (
                <PdfDocument
                    file={file}
                    first={detected?.kind === "pdf" ? detected : undefined}
                    native={nativePDF}
                    asText={asText}
                    onText={(value) => setTextFile(value ? identity : undefined)}
                />
            )}
            {image && (
                <AttachmentImage
                    file={file}
                    src={detected?.kind === "image" ? detected.src : undefined}
                />
            )}
            {(inspect || requestText) && (
                <QueryStatus
                    query={requestText ? text : first}
                    label="Opening file…"
                    source="File preview"
                />
            )}
            {preview?.kind === "recording" && (
                <AttachmentMedia name={file.name} blob={preview.blob} />
            )}
            {preview?.kind === "document" && <OfficeDocument content={preview.content} />}
            {doc &&
                (doc.text.startsWith("diff --git ") ? (
                    <ChatDiffPreview text={doc.text} truncated={doc.truncated} />
                ) : (
                    <TextFilePreview
                        name={file.name}
                        mediaType={file.mail ? mailMedia : file.mediaType}
                        text={doc.text}
                        truncated={doc.truncated}
                    />
                ))}
            <ActionGroup
                className={
                    actions
                        ? "ml-auto group-data-expanded/inspector:max-w-lg"
                        : "ml-auto group-data-expanded/inspector:max-w-xs"
                }
            >
                <a
                    href={fileUrl(file)}
                    download={file.mail ? "" : file.name}
                    className={buttonStyles({
                        variant: "secondary",
                        fullWidth: true,
                    })}
                >
                    <Download size={16} aria-hidden="true" />
                    Download
                </a>
                {actions}
            </ActionGroup>
        </div>
    );
    return (
        <Inspector
            compactTitle="File"
            returnTo={returnTo}
            triggerId={navigation?.triggerId}
            contentRef={body}
            title={file.name}
            onClose={onClose}
            navigation={
                navigation && (
                    <div className="flex items-center justify-between gap-1 @min-[32rem]/inspector:justify-start">
                        <IconButton
                            icon={ChevronLeft}
                            label="Previous file"
                            disabled={!navigation.onPrevious}
                            onClick={navigation.onPrevious}
                        />
                        <span className="text-center text-sm whitespace-nowrap text-primary-400 tabular-nums @max-[19rem]/inspector:sr-only @min-[24rem]/inspector:min-w-16">
                            {navigation.position}
                        </span>
                        <IconButton
                            icon={navigation.nextError ? RotateCw : ChevronRight}
                            label={navigation.nextError ? "Retry next file" : "Next file"}
                            busy={navigation.nextPending}
                            disabled={!navigation.onNext}
                            onClick={navigation.onNext}
                        />
                    </div>
                )
            }
        >
            {content}
        </Inspector>
    );
}
