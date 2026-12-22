import {
    Badge,
    Button,
    ErrorNotice,
    FileDropZone,
    Inspector,
    Notice,
    Select,
} from "@homelab/ui";
import { BookCheck, FileUp, Import } from "lucide-react";
import { useRef, useState } from "react";

import { useOperation } from "../operations/useOperation";
import { readSummaries } from "./import";
import { KnowledgeEditor } from "./KnowledgeEditor";
import { KnowledgeMaterials } from "./KnowledgeMaterials";
import { type Entry, knowledge, type Summary } from "./library";

/** Preview local files as text before an explicit import. Each saved key is safe to retry.
 * @param props - Available pages, dismissal and navigation to the last imported entry.
 * @returns A local file picker and one reviewed import at a time.
 */
export function KnowledgeImport({
    entries,
    onSaved,
    onClose,
}: {
    readonly entries: Entry[];
    readonly onSaved: (id: string) => void;
    readonly onClose: () => void;
}) {
    const input = useRef<HTMLInputElement>(null);
    const [reading, setReading] = useState(false);
    const [problem, setProblem] = useState<Error>();
    const [pages, setPages] = useState<Summary[]>([]);
    const [draft, setDraft] = useState<{ title: string; content: string }>();
    const [pos, setPos] = useState(0);
    const [done, setDone] = useState(0);
    const [last, setLast] = useState<string>();
    const submit = useOperation(async (start: number, signal) => {
        for (let i = start; i < pages.length; i++) {
            signal.throwIfAborted();
            setPos(i);
            const page = await knowledge.import.mutate(pages[i]!, { signal });
            setDone(i + 1);
            setLast(page.id);
        }
    });
    const pending = reading || submit.isPending;
    const page = pages[pos];
    async function load(files: File[]) {
        if (pending || files.length === 0) return;
        setProblem(undefined);
        setPages([]);
        setLast(undefined);
        setDone(0);
        setPos(0);
        setReading(true);
        submit.reset();
        try {
            const file = files[0]!;
            if (files.length > 1 || !/[.](?:md|markdown|txt|json)$/iu.test(file.name))
                throw new Error(
                    "Choose a Markdown file, a text file or a page collection (.json)."
                );
            if (file.size > 4 * 1024 * 1024)
                throw new Error("Choose a file smaller than 4 MiB.");
            const data = new TextDecoder("utf-8", { fatal: true }).decode(
                await file.arrayBuffer()
            );
            if (data.includes("\0") || !data.trim())
                throw new Error("The file contains no readable text.");
            if (/[.]json$/iu.test(file.name)) {
                setPages(readSummaries(JSON.parse(data), entries));
            } else {
                if (data.length > 500_000)
                    throw new Error(
                        "Split the file into pages of 500,000 characters or less."
                    );
                setDraft({
                    title: (
                        data.match(/^# (.+)$/mu)?.[1] ??
                        file.name.replace(/\.[^.]+$/u, "")
                    ).slice(0, 160),
                    content: data,
                });
            }
        } catch (error) {
            if (error instanceof SyntaxError)
                setProblem(
                    new Error("Choose a valid collection of Knowledge pages (.json).")
                );
            else
                setProblem(
                    error instanceof Error
                        ? error
                        : new Error("Unable to read this file.")
                );
        } finally {
            setReading(false);
        }
    }
    if (draft)
        return (
            <KnowledgeEditor
                {...draft}
                entries={entries}
                onSaved={onSaved}
                onClose={onClose}
            />
        );
    const complete = !!last && done === pages.length;
    return (
        <Inspector
            title="Import pages"
            icon={Import}
            editor
            dismissible={!pending}
            onClose={onClose}
            returnTo="knowledge"
            footer={
                page && (
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <output className="text-sm text-primary-300 tabular-nums">
                            {done} / {pages.length} processed
                        </output>
                        {complete ? (
                            <Button
                                icon={BookCheck}
                                onClick={() => {
                                    onClose();
                                    onSaved(last);
                                }}
                            >
                                View page
                            </Button>
                        ) : (
                            <Button
                                icon={Import}
                                busy={pending}
                                onClick={() => submit.mutate(done)}
                            >
                                {done ? "Resume import" : "Import pages"}
                            </Button>
                        )}
                    </div>
                )
            }
        >
            <div className="min-w-0 space-y-4">
                <FileDropZone
                    label="Drop one file"
                    disabled={pending}
                    onFiles={(files) => void load(files)}
                >
                    <input
                        ref={input}
                        type="file"
                        hidden
                        accept=".json,.md,.markdown,.txt"
                        onChange={(event) => {
                            void load([...(event.target.files ?? [])]);
                            event.target.value = "";
                        }}
                    />
                    <div className="flex flex-col items-center gap-3 rounded-xl border border-dashed border-primary-600 bg-surface-card px-4 py-6 text-center text-sm text-primary-300">
                        <Button
                            variant="secondary"
                            icon={FileUp}
                            disabled={pending}
                            onClick={() => input.current?.click()}
                        >
                            Choose file
                        </Button>
                        <p>Markdown, text or a collection of pages (.json)</p>
                    </div>
                </FileDropZone>
                {problem && <ErrorNotice error={problem} />}
                {!page && !pending && <KnowledgeMaterials />}
                {submit.isError && (
                    <ErrorNotice error={submit.error} source={page?.title} />
                )}
                {page && (
                    <>
                        {!complete && (
                            <Notice tone="neutral">
                                {pages.filter((p) => !p.private).length} of {pages.length}{" "}
                                pages will be shared with agents and eligible for semantic
                                search. Review for secrets before importing.
                            </Notice>
                        )}
                        <Select
                            label="Preview"
                            disabled={pending}
                            value={String(pos)}
                            options={pages.map((p, i) => ({
                                value: String(i),
                                label: i + 1 + " · " + p.title,
                            }))}
                            onChange={(next) => setPos(Number(next))}
                        />
                        <section className="min-w-0 space-y-3 rounded-xl border border-primary-700 bg-surface-card p-4 text-sm leading-relaxed wrap-anywhere">
                            <Badge tone={page.private ? "neutral" : "info"}>
                                {page.private ? "Only me" : "Shared"}
                            </Badge>
                            <h3 className="font-semibold">{page.title}</h3>
                            <p className="whitespace-pre-wrap text-primary-200">
                                {page.content}
                            </p>
                            <ul className="space-y-2 border-t border-primary-700 pt-3 text-xs text-primary-300">
                                {page.sources.map((source, i) => (
                                    <li key={i}>
                                        {[
                                            source.label,
                                            source.date,
                                            source.url,
                                            source.claim,
                                        ]
                                            .filter(Boolean)
                                            .join(" · ")}
                                    </li>
                                ))}
                            </ul>
                        </section>
                    </>
                )}
            </div>
        </Inspector>
    );
}
