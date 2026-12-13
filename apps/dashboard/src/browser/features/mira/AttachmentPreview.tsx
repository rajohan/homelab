import { describeFile } from "@homelab/contracts/files";
import { attachmentText } from "@homelab/contracts/generated/httpValidators";
import type { MiraAttachment } from "@homelab/contracts/mira";
import {
    ActionGroup,
    buttonStyles,
    ErrorNotice,
    IconButton,
    LoadingState,
    Modal,
    TextFilePreview,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, Download } from "lucide-react";
import {
    type ReactNode,
    useEffect,
    useEffectEvent,
    useLayoutEffect,
    useRef,
} from "react";

import { attachmentUrl } from "./attachmentUrl";
import { ChatDiffPreview } from "./ChatDiffPreview";
import { isDrawing } from "./libraryFile";

/**
 * Preview a file in the shared scrollable modal: images and SVG drawings as passive images,
 * PDFs in the browser's own viewer, and other documents as bounded extracted text.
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
    readonly file: Pick<MiraAttachment, "id" | "name" | "mediaType" | "bytes">;
    readonly onClose: () => void;
    /** The file's place in a list, and the steps to its neighbours when there are any. */
    readonly navigation?:
        | {
              readonly position: string;
              readonly onPrevious?: (() => void) | undefined;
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
    const image = describeFile(file).kind === "image" || isDrawing(file);
    const pdf = file.mediaType === "application/pdf";
    const text = useQuery({
        queryKey: ["operations", "mira", "file-text", file.id],
        enabled: !image && !pdf,
        queryFn: async ({ signal }) => {
            const response = await fetch(attachmentUrl(file.id, "text"), { signal });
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
            event.defaultPrevented ||
            event.altKey ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey ||
            (target instanceof HTMLElement &&
                (target.isContentEditable ||
                    ["INPUT", "SELECT", "TEXTAREA"].includes(target.tagName)))
        )
            return;
        let move: (() => void) | undefined;
        if (event.key === "ArrowLeft") move = navigation?.onPrevious;
        else if (event.key === "ArrowRight") move = navigation?.onNext;
        if (!move) return;
        // A focused wide diff, table or code sample owns both arrows, even at its edges.
        if (
            target instanceof HTMLElement &&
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
    return (
        <Modal
            contentRef={body}
            title={file.name}
            onClose={onClose}
            size="detail"
            navigation={
                navigation && (
                    <div className="flex items-center justify-between gap-1 sm:justify-start">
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
                            icon={ChevronRight}
                            label="Next file"
                            disabled={!navigation.onNext}
                            onClick={navigation.onNext}
                        />
                    </div>
                )
            }
        >
            <div key={file.id} className="space-y-4">
                {image && (
                    <img
                        src={attachmentUrl(file.id, "inline")}
                        alt={file.name}
                        className={`mx-auto max-w-full rounded-lg object-contain ${navigation ? "max-h-[70dvh]" : "max-h-[60dvh]"}`}
                    />
                )}
                {pdf && (
                    <iframe
                        src={attachmentUrl(file.id, "inline")}
                        title={file.name}
                        className={`w-full rounded-lg bg-white ${navigation ? "h-[70dvh]" : "h-[60dvh]"}`}
                    />
                )}
                {!image && !pdf && text.isPending && (
                    <LoadingState label="Reading document…" />
                )}
                {text.error && <ErrorNotice error={text.error} />}
                {text.data?.text.startsWith("diff --git ") ? (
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
                )}
                <ActionGroup
                    className={actions ? "ml-auto max-w-lg" : "ml-auto max-w-xs"}
                >
                    <a
                        href={attachmentUrl(file.id)}
                        download={file.name}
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
        </Modal>
    );
}
