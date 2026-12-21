import { ChoiceBar, IconButton, Input, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, File, FileText } from "lucide-react";
import { type KeyboardEvent, useState } from "react";

import { AttachmentImage } from "./AttachmentImage";
import { fileUrl, type ReadableFile } from "./attachmentUrl";
import { readFilePreview } from "./readFilePreview";

/** Keep the PDF page separate from the list of files in the inspector.
 * @param props - The selected file, detected first page and text view switch.
 * @returns A native document for stored PDFs when supported, otherwise one inert page at a time.
 */
export function PdfDocument({
    file,
    first,
    native,
    asText,
    onText,
}: {
    readonly file: ReadableFile;
    readonly first: { readonly pages: number; readonly src: string } | undefined;
    readonly native: boolean;
    readonly asText: boolean;
    readonly onText: (asText: boolean) => void;
}) {
    const [number, setNumber] = useState(1);
    const [draft, setDraft] = useState<string>();
    const pages = first?.pages ?? 1;
    const current = useQuery({
        queryKey: [
            "operations",
            file.mail ? "mail" : "mira",
            "pdf-page",
            file.mail,
            file.id,
            number,
        ],
        enabled: !asText && !!first && number > 1,
        gcTime: 0,
        retry: false,
        staleTime: Infinity,
        queryFn: async ({ signal }) => {
            const result = await readFilePreview(file, "inline", signal, number);
            if (result.kind !== "pdf" || result.pages !== pages)
                throw new Error("The document has changed. Reopen the attachment.");
            return result;
        },
    });
    const page = number === 1 ? first : current.data;
    function go(destination: number) {
        if (!Number.isInteger(destination) || destination < 1 || destination > pages)
            return;
        setDraft(undefined);
        setNumber(destination);
    }
    function step(event: KeyboardEvent<HTMLButtonElement>) {
        if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
            // Arrow keys elsewhere still select the previous or next attachment.
            event.preventDefault();
            go(number + (event.key === "ArrowLeft" ? -1 : 1));
        }
    }
    const target = Number(draft ?? number);
    return (
        <>
            <div className="@container/pdf">
                <div className="flex flex-wrap items-center justify-between gap-2 @max-[26rem]/pdf:[&>fieldset]:w-full @max-[26rem]/pdf:[&>fieldset:first-child>button]:flex-1">
                    <ChoiceBar
                        label="PDF view"
                        value={asText ? "text" : "page"}
                        options={[
                            { value: "page", label: "Document", icon: File },
                            { value: "text", label: "Text", icon: FileText },
                        ]}
                        onChange={(view) => onText(view === "text")}
                    />
                    {!asText && pages > 1 && (
                        <fieldset
                            aria-label="PDF pages"
                            className="flex min-w-0 items-center justify-between gap-1 @max-[26rem]/pdf:w-full"
                        >
                            <IconButton
                                label="Previous page"
                                icon={ChevronLeft}
                                aria-disabled={number === 1}
                                className="aria-disabled:opacity-50"
                                onClick={() => go(number - 1)}
                                onKeyDown={step}
                            />
                            <div className="flex min-w-0 items-center gap-2 text-sm tabular-nums">
                                <Input
                                    aria-label="Page number"
                                    inputMode="numeric"
                                    enterKeyHint="go"
                                    autoComplete="off"
                                    className="w-14 min-w-0 px-1 text-center"
                                    value={draft ?? String(number)}
                                    maxLength={10}
                                    onChange={(event) => {
                                        if (/^[0-9]*$/.test(event.target.value))
                                            setDraft(event.target.value);
                                    }}
                                    onFocus={(event) => event.target.select()}
                                    invalid={target < 1 || target > pages}
                                    onBlur={() => setDraft(undefined)}
                                    onKeyDown={(event) => {
                                        if (event.key === "Enter") {
                                            event.preventDefault();
                                            go(target);
                                        } else if (
                                            event.key === "Escape" &&
                                            draft !== undefined
                                        ) {
                                            event.preventDefault();
                                            event.stopPropagation();
                                            setDraft(undefined);
                                        }
                                    }}
                                />
                                <span
                                    aria-hidden="true"
                                    className="whitespace-nowrap text-primary-300"
                                >
                                    / {pages}
                                </span>
                                <span className="sr-only" aria-live="polite">
                                    Page {number} of {pages}
                                </span>
                            </div>
                            <IconButton
                                label="Next page"
                                icon={ChevronRight}
                                aria-disabled={number === pages}
                                className="aria-disabled:opacity-50"
                                onClick={() => go(number + 1)}
                                onKeyDown={step}
                            />
                        </fieldset>
                    )}
                </div>
            </div>
            {!asText && native && (
                <iframe
                    src={fileUrl(file, "inline")}
                    title={file.name}
                    className="h-[70dvh] w-full rounded-lg bg-white"
                />
            )}
            {!asText && number > 1 && (
                <QueryStatus
                    query={current}
                    label={`Reading page ${number}…`}
                    source="PDF preview"
                />
            )}
            {!asText && page && (
                <AttachmentImage
                    key={number}
                    file={file}
                    src={page.src}
                    alt={`${file.name}, page ${number} of ${pages}`}
                />
            )}
        </>
    );
}
