import { httpOperations } from "@homelab/contracts/generated/http";
import type {
    MiraAttachment,
    MiraFileCategory,
    MiraFileCounts,
    MiraFileFilter,
    MiraLibraryFile,
} from "@homelab/contracts/mira";
import { formatDateTimeParts, formatMetric } from "@homelab/ui";

import { attachmentUrl } from "./attachmentUrl";

/** A part of the library: every file, one source, or one specialist agent's files. */
export type FileScope =
    | "all"
    | Exclude<NonNullable<MiraFileFilter["source"]>, "agent">
    | `agent:${string}`;

/** The type tabs in display order, with the server's category each one selects. */
export const fileCategories: readonly {
    readonly value: MiraFileCategory | "all";
    /** The tab's label. */
    readonly label: string;
    /** One file's type, as a list row shows it. */
    readonly kind: string;
}[] = [
    { value: "all", label: "All", kind: "File" },
    { value: "image", label: "Images", kind: "Image" },
    { value: "document", label: "Documents", kind: "Document" },
    { value: "code", label: "Code", kind: "Code" },
    { value: "spreadsheet", label: "Spreadsheets", kind: "Spreadsheet" },
    { value: "audioVideo", label: "Audio and video", kind: "Audio or video" },
    { value: "other", label: "Other", kind: "Other" },
];

/** The fixed sources of the library rail, before and after the agents. */
export const fileSources = {
    all: "All files",
    recent: "Recent",
    shared: "Chat attachments",
    work: "Work files",
    uploads: "Uploads",
    mira: "Mira",
    automations: "Automations",
    tasks: "Tasks",
    notInChat: "Not in a chat",
} as const satisfies Readonly<Record<Exclude<FileScope, `agent:${string}`>, string>>;

/**
 * Turn a library scope into the source filter of the files query.
 * @param scope - The selected rail entry.
 * @returns The source and, for an agent, its id; nothing for all files.
 */
export function scopeFilter(scope: FileScope): Pick<MiraFileFilter, "source" | "agent"> {
    if (scope === "all") return {};
    if (scope.startsWith("agent:")) return { source: "agent", agent: scope.slice(6) };
    return { source: scope as Exclude<FileScope, "all" | `agent:${string}`> };
}

/**
 * Name a library scope for its heading.
 * @param scope - The selected rail entry.
 * @param counts - The first page's counts, which carry the agents' names.
 * @param agents - The agents' profiles, for an agent the counts no longer list.
 * @returns A short title such as "Uploads" or the agent's name.
 */
export function scopeTitle(
    scope: FileScope,
    counts: MiraFileCounts | undefined,
    agents: readonly { readonly id: string; readonly name: string }[] | undefined
): string {
    if (!scope.startsWith("agent:"))
        return fileSources[scope as keyof typeof fileSources];
    const id = scope.slice(6);
    return (
        counts?.sources.agents?.find((agent) => agent.id === id)?.name ??
        agents?.find((agent) => agent.id === id)?.name ??
        "Agent"
    );
}

/**
 * Count the files of a scope from the first page's counts.
 * @param scope - The rail entry to count.
 * @param counts - The first page's counts, when loaded.
 * @returns The number of matching files, or undefined before the counts load.
 */
export function scopeCount(
    scope: FileScope,
    counts: MiraFileCounts | undefined
): number | undefined {
    if (!counts) return undefined;
    if (scope.startsWith("agent:")) {
        const id = scope.slice(6);
        return counts.sources.agents?.find((agent) => agent.id === id)?.count ?? 0;
    }
    return counts.sources[scope as keyof typeof fileSources] ?? undefined;
}

/**
 * Give a file's short type label for its badge, such as PDF, MD or TS.
 * @param file - The file's display name and verified media type.
 * @returns At most five upper-case characters.
 */
export function fileBadge(file: Pick<MiraLibraryFile, "name" | "mediaType">): string {
    const name = file.name.toLowerCase();
    const dot = name.lastIndexOf(".");
    const extension = dot > 0 && dot < name.length - 1 ? name.slice(dot + 1) : "";
    if (/^[a-z0-9]{1,5}$/.test(extension)) return extension.toUpperCase();
    if (file.mediaType === "application/pdf") return "PDF";
    if (name.startsWith("dockerfile")) return "DOCK";
    if (name.startsWith(".env")) return "ENV";
    return file.mediaType.startsWith("text/") ? "TXT" : "FILE";
}

/**
 * Tell whether a stored file is an SVG drawing, which the server keeps as UTF-8 text.
 * @param file - The file's display name and verified media type.
 * @returns True for a text file named `.svg`, which the viewer shows as an image.
 */
export function isDrawing(file: Pick<MiraAttachment, "name" | "mediaType">): boolean {
    return file.mediaType.startsWith("text/plain") && /\.svg$/i.test(file.name);
}

/**
 * Tell whether the server draws a thumbnail of a file.
 * @param file - The file's display name and verified media type.
 * @returns True for stored images, SVG drawings and PDFs.
 */
export function hasThumbnail(file: Pick<MiraAttachment, "name" | "mediaType">): boolean {
    return (
        file.mediaType.startsWith("image/") ||
        file.mediaType === "application/pdf" ||
        isDrawing(file)
    );
}

/**
 * Label the destination of a file link according to the available evidence.
 * @param chat - A conversation and, for delivered files, a message to scroll to.
 * @returns The action shown in both the menu and the preview.
 */
export function fileChatLabel(
    chat: NonNullable<MiraLibraryFile["conversation"]>
): string {
    return chat.messageId ? "Show in chat" : "Open related chat";
}

/**
 * Describe where a file is, for the line under its name.
 * @param file - A library row.
 * @returns The conversation's title, or who made the file when no chat has it.
 */
export function fileOrigin(file: MiraLibraryFile): string {
    if (file.conversation)
        return file.conversation.messageId
            ? file.conversation.title
            : `Work file · ${file.conversation.title}`;
    if (file.agent) return file.agent.name;
    if (file.automation) return file.automation.name;
    if (file.origin === "mira") return "Mira";
    if (file.origin === "helper") return "Helper";
    if (file.origin === "specialist") return "Former specialist";
    if (file.origin === "agent") return "Agent";
    return fileSources.notInChat;
}

/**
 * Format a file's size and date for a grid or masonry card.
 * @param file - A library row.
 * @returns For example "1.2 MiB · 05.12.2026".
 */
export function fileFacts(file: Pick<MiraLibraryFile, "bytes" | "createdAt">): string {
    return `${formatMetric(file.bytes, "bytes")} · ${formatDateTimeParts(file.createdAt)[0]}`;
}

/**
 * Keep only the fields a chat attachment carries.
 * @param file - A library row.
 * @returns The attachment to add to a message draft.
 */
export function libraryAttachment(file: MiraLibraryFile): MiraAttachment {
    const { id, name, mediaType, bytes, createdAt } = file;
    return { id, name, mediaType, bytes, createdAt };
}

/**
 * Delete stored files in one request: all of them, or none when the server refuses one.
 * @param ids - The files to delete, at most `httpOperations.attachmentDeleteMany.maxItems`.
 * @param signal - Cancels the request.
 * @throws {Error} When the server refuses, with its explanation when it gave one.
 */
export async function deleteLibraryFiles(ids: readonly string[], signal?: AbortSignal) {
    const { attachmentDelete, attachmentDeleteMany } = httpOperations;
    const [only] = ids;
    // One file uses its own route; a selection is deleted together through the collection.
    const response =
        ids.length === 1 && only
            ? await fetch(attachmentUrl(only, "delete"), {
                  method: attachmentDelete.method,
                  ...(signal ? { signal } : {}),
              })
            : await fetch(attachmentDeleteMany.path, {
                  method: attachmentDeleteMany.method,
                  headers: { "content-type": attachmentDeleteMany.requestMediaType },
                  body: JSON.stringify({ ids }),
                  ...(signal ? { signal } : {}),
              });
    if (response.ok) return;
    const body: unknown = await response.json().catch(() => null);
    throw new Error(
        body &&
            typeof body === "object" &&
            "message" in body &&
            typeof body.message === "string"
            ? body.message
            : "The files could not be removed. Refresh and try again."
    );
}

/**
 * Download files one after another through the browser's own download handling.
 * @param files - The files to save, each under its own name.
 */
export function downloadFiles(files: readonly Pick<MiraLibraryFile, "id" | "name">[]) {
    for (const [index, file] of files.entries()) {
        // Browsers drop rapid successive downloads, so space them out a little.
        setTimeout(() => {
            const link = document.createElement("a");
            link.href = attachmentUrl(file.id);
            link.download = file.name;
            document.body.append(link);
            link.click();
            link.remove();
        }, index * 300);
    }
}
