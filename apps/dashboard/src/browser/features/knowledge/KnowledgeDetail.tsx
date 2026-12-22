import {
    Badge,
    Button,
    ConfirmDialog,
    DropdownMenu,
    formatDateTimeParts,
    Inspector,
    Notice,
    QueryStatus,
} from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import {
    Archive,
    ArchiveRestore,
    BookOpen,
    Bot,
    Download,
    History,
    LockKeyhole,
    Pencil,
} from "lucide-react";
import { useRef, useState } from "react";

import { ChatDiffPreview } from "../mira/ChatDiffPreview";
import { MemoryEditor } from "../mira/MemoryEditor";
import { useOperation } from "../operations/useOperation";
import { prepareQuestion } from "../operator/operatorContext";
import { dayLabel, exportPage, pageDiff } from "./document";
import { KnowledgeBody } from "./KnowledgeBody";
import { KnowledgeEditor } from "./KnowledgeEditor";
import { KnowledgeHistory } from "./KnowledgeHistory";
import { KnowledgePublication } from "./KnowledgePublication";
import {
    baseKey,
    type Entry,
    kinds,
    knowledge,
    type Library,
    type Page,
    type PickPage,
    state,
    symbol,
} from "./library";

/** Keep a page, its previous versions and its draft in one Inspector column.
 * @param props - Stable selection and its active or archived metadata.
 * @returns One reader, one version comparison or one editor.
 */
export function KnowledgeDetail({
    id,
    entry,
    index,
    entries,
    history,
    archived: archiveRoute,
    select,
    onClose,
    trigger,
}: {
    readonly id: string;
    readonly trigger: string | undefined;
    readonly entry: Entry | undefined;
    readonly index: Library;
    readonly entries: Entry[];
    readonly history: boolean;
    readonly archived: boolean;
    readonly select: PickPage;
    readonly onClose: () => void;
}) {
    const navigate = useNavigate();
    const viewport = useRef<HTMLElement>(null);
    const client = useQueryClient();
    const [draft, setDraft] = useState<Page>();
    const [confirm, setConfirm] = useState<Page>();
    const query = useQuery({
        queryKey: [...baseKey, "page", id],
        queryFn: ({ signal }) => knowledge.view.query({ id }, { signal }),
        refetchInterval: (state) =>
            state.state.data?.publication?.active ? 5000 : false,
    });
    const page = query.data;
    const archived = page?.archived ?? archiveRoute;
    const change = useOperation((current: Page) =>
        knowledge.archive.mutate({
            current: { id, version: current.version },
            archived: !archived,
        })
    );
    const privatePage = !!page?.metadata?.private;
    const badge = entry && state(entry);
    const release = page?.origin?.startsWith("docs/");
    const fallbackLabel = page ? "Memory" : "Page";
    const label = page?.metadata ? kinds[page.metadata.kind][2] : fallbackLabel;
    const closeEditor = () => setDraft(undefined);
    if (draft)
        return draft.metadata ? (
            <KnowledgeEditor
                page={draft}
                entries={entries}
                onClose={closeEditor}
                onSaved={() => select(id)}
            />
        ) : (
            <MemoryEditor
                memory={{
                    id,
                    title: draft.title,
                    content: draft.content,
                    version: draft.version,
                    updatedAt: draft.updatedAt,
                    general: draft.general,
                    deletedAt: null,
                }}
                onClose={closeEditor}
            />
        );
    const toolbar = page && (
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
            {archived ? (
                <Button icon={ArchiveRestore} onClick={() => setConfirm(page)}>
                    Reopen page
                </Button>
            ) : (
                <>
                    {(entry?.hasHistory || history) && (
                        <Button
                            variant="secondary"
                            size="sm"
                            icon={history ? BookOpen : History}
                            onClick={() => select(id, !history)}
                        >
                            {history ? label : "History"}
                        </Button>
                    )}
                    {!history && (
                        <Button size="sm" icon={Pencil} onClick={() => setDraft(page)}>
                            Edit
                        </Button>
                    )}
                </>
            )}
            <DropdownMenu
                label="Page actions"
                actions={[
                    ...(!archived && page.metadata && !privatePage
                        ? [
                              {
                                  id: "ask",
                                  label: "Ask Mira",
                                  icon: Bot,
                                  onSelect: () =>
                                      void navigate(
                                          prepareQuestion(
                                              client,
                                              "Check Knowledge page " +
                                                  page.id +
                                                  " at version " +
                                                  page.version +
                                                  " with mira_knowledge_read. Check the evidence, dates and related decisions before answering.\n\n"
                                          )
                                      ),
                              },
                          ]
                        : []),
                    {
                        id: "export",
                        label: "Download Markdown",
                        icon: Download,
                        onSelect: () => exportPage(page, index),
                    },
                    ...(!archived && !release && page.metadata
                        ? [
                              {
                                  id: "archive",
                                  label: "Archive page",
                                  icon: Archive,
                                  onSelect: () => setConfirm(page),
                              },
                          ]
                        : []),
                ]}
            />
        </div>
    );
    return (
        <Inspector
            title={page?.title ?? entry?.title ?? "Knowledge"}
            compactTitle={history ? "History" : label}
            icon={entry ? symbol(entry) : BookOpen}
            contentRef={viewport}
            triggerId={trigger}
            returnTo="knowledge"
            onClose={onClose}
            footer={toolbar}
        >
            <div className="min-w-0 space-y-4">
                <QueryStatus query={query} label="Loading page…" />
                {page && (
                    <>
                        <header className="flex flex-wrap items-center gap-2 border-b border-primary-700 pb-4 text-xs leading-5 wrap-anywhere text-primary-400">
                            {archived ? (
                                <Badge tone="neutral">Archived</Badge>
                            ) : (
                                badge && <Badge tone={badge[1]}>{badge[0]}</Badge>
                            )}
                            {privatePage && (
                                <span className="inline-flex items-center gap-1">
                                    <LockKeyhole size={13} aria-hidden="true" /> Only me
                                </span>
                            )}
                            {page.metadata && <span>{page.metadata.area}</span>}
                            <span>
                                v{page.version}
                                {page.editor !== "release" && " · " + page.editor}
                            </span>
                            <time dateTime={page.updatedAt}>
                                {formatDateTimeParts(page.updatedAt).join(" ")}
                            </time>
                            {page.metadata?.checked && (
                                <time dateTime={page.metadata.checked}>
                                    Checked {dayLabel(page.metadata.checked)}
                                </time>
                            )}
                        </header>
                        {!history && page.incoming && !page.reconcile && (
                            <KnowledgePublication
                                key={page.id + "-" + page.version}
                                page={page}
                            />
                        )}
                        {!history && page.reconcile && (
                            <div className="space-y-3">
                                <Notice tone="warning">
                                    {page.incoming
                                        ? "The release and this page both changed. Compare them before saving."
                                        : "The release no longer includes this file. Review the saved page."}
                                </Notice>
                                {page.incoming && (
                                    <ChatDiffPreview
                                        text={pageDiff(page, {
                                            ...page,
                                            content: page.incoming,
                                        })}
                                        truncated={false}
                                    />
                                )}
                            </div>
                        )}
                        {history && !archived ? (
                            <KnowledgeHistory
                                page={page}
                                index={index}
                                done={() => select(id)}
                            />
                        ) : (
                            <KnowledgeBody
                                key={page.version}
                                viewport={viewport}
                                page={page}
                                index={index}
                            />
                        )}
                    </>
                )}
            </div>
            {confirm && (
                <ConfirmDialog
                    title={archived ? "Reopen page?" : "Archive page?"}
                    confirmLabel={archived ? "Reopen" : "Archive"}
                    variant={archived ? "primary" : "danger"}
                    description={
                        archived
                            ? "The page will return to the library with its existing visibility."
                            : "This removes the page from search and agent context. You can reopen it from the archive."
                    }
                    onClose={() => setConfirm(undefined)}
                    onConfirm={async () => {
                        await change.mutateAsync(confirm);
                        setConfirm(undefined);
                        onClose();
                    }}
                />
            )}
        </Inspector>
    );
}
