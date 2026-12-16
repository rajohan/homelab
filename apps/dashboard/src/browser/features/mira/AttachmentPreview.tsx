import { describeFile } from "@homelab/contracts/files";
import { attachmentText } from "@homelab/contracts/generated/httpValidators";
import {
    ActionGroup,
    buttonStyles,
    ChoiceBar,
    ErrorNotice,
    IconButton,
    Inspector,
    Modal,
    QueryStatus,
    RetryNotice,
    TextFilePreview,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import {
    ChevronLeft,
    ChevronRight,
    Download,
    FileText,
    Image,
    RotateCw,
} from "lucide-react";
import {
    type ReactNode,
    useEffect,
    useEffectEvent,
    useLayoutEffect,
    useRef,
    useState,
} from "react";

import { AttachmentImage } from "./AttachmentImage";
import { fileUrl, type ReadableFile } from "./attachmentUrl";
import { ChatDiffPreview } from "./ChatDiffPreview";
import { isDrawing } from "./libraryFile";

/**
 * Show images and SVG drawings as passive images in the library or a chat,
 * PDFs as a passive page or in the native viewer, and documents as bounded text.
 * With navigation it becomes a large viewer that steps through a list of files with its
 * buttons and the left and right arrow keys.
 * @returns A safe preview and a direct authenticated download of the original file.
 */
export function AttachmentPreview({
    file,
    onClose,
    navigation,
    actions,
}: {
    readonly file: ReadableFile;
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
    const body = useRef<HTMLElement>(null);
    useLayoutEffect(() => {
        // A file switch can remove the focused control or disable the last arrow.
        body.current?.focus({ preventScroll: true });
        body.current?.scrollTo(0, 0);
    }, [file.id]);
    const { kind } = describeFile(file);
    const image = kind === "image" || isDrawing(file);
    const pdf = kind === "pdf";
    const [textFile, setTextFile] = useState<string>();
    const asText = pdf && textFile === file.id;
    const nativePDF = pdf && !file.mail && navigator.pdfViewerEnabled;
    const showText = !image && (!pdf || asText);
    const text = useQuery({
        queryKey: file.mail
            ? ["operations", "mail", "file-text", file.mail, file.id]
            : ["operations", "mira", "file-text", file.id],
        ...(file.mail && { gcTime: 0, retry: false }),
        enabled: showText,
        queryFn: async ({ signal }) => {
            const response = await fetch(fileUrl(file, "text"), { signal });
            if (!response.ok)
                throw new Error(
                    "The document preview is unavailable. You can download the original file."
                );
            const preview: unknown = await response.json();
            if (!attachmentText.checkOutput(preview))
                throw new Error("The document preview could not be verified.");
            return preview;
        },
    });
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
        <div key={file.id} className="space-y-4">
            {navigation?.nextError && navigation.onNext && (
                <RetryNotice busy={navigation.nextPending} onRetry={navigation.onNext}>
                    <ErrorNotice source="Next file" error={navigation.nextError} />
                </RetryNotice>
            )}
            {pdf && (
                <ChoiceBar
                    label="PDF view"
                    value={asText ? "text" : "page"}
                    options={[
                        {
                            value: "page",
                            label: nativePDF ? "Document" : "First page",
                            icon: Image,
                        },
                        { value: "text", label: "Text", icon: FileText },
                    ]}
                    onChange={(view) =>
                        setTextFile(view === "text" ? file.id : undefined)
                    }
                />
            )}
            {(image || (pdf && !nativePDF && !asText)) && (
                <AttachmentImage file={file} large={!!navigation} />
            )}
            {nativePDF && !asText && (
                <iframe
                    src={fileUrl(file, "inline")}
                    title={file.name}
                    className={`w-full rounded-lg bg-white ${navigation ? "h-[70dvh]" : "h-[60dvh]"}`}
                />
            )}
            {showText && (
                <QueryStatus
                    query={text}
                    label="Reading document…"
                    source="File preview"
                />
            )}
            {showText &&
                (text.data?.text.startsWith("diff --git ") ? (
                    <ChatDiffPreview
                        text={text.data.text}
                        truncated={text.data.truncated}
                    />
                ) : (
                    text.data && (
                        <TextFilePreview
                            name={file.name}
                            mediaType={file.mediaType}
                            text={text.data.text}
                            truncated={text.data.truncated}
                        />
                    )
                ))}
            <ActionGroup className={actions ? "ml-auto max-w-lg" : "ml-auto max-w-xs"}>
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
    if (!navigation)
        return (
            <Modal contentRef={body} title={file.name} onClose={onClose} size="wide">
                {content}
            </Modal>
        );
    return (
        <Inspector
            compactTitle="File"
            returnTo="files"
            triggerId={navigation.triggerId}
            contentRef={body}
            title={file.name}
            onClose={onClose}
            navigation={
                <div className="flex items-center justify-between gap-1 @min-[32rem]/inspector:justify-start">
                    <IconButton
                        icon={ChevronLeft}
                        label="Previous file"
                        disabled={!navigation.onPrevious}
                        onClick={navigation.onPrevious}
                    />
                    <span className="min-w-16 text-center text-sm text-primary-400 tabular-nums">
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
            }
        >
            {content}
        </Inspector>
    );
}
