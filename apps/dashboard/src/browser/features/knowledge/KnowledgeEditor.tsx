import {
    Button,
    DatePicker,
    FormField,
    Input,
    Markdown,
    MultiSelect,
    Notice,
    Select,
    Switch,
    Textarea,
} from "@homelab/ui";
import { BookOpen, CodeXml, Eye, Link2, Plus } from "lucide-react";
import { useState } from "react";

import { DashboardMarkdownField } from "../mira/DashboardMarkdownField";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { KnowledgeSource } from "./KnowledgeSource";
import {
    areas,
    type Edit,
    type Entry,
    type Kind,
    kindOptions,
    knowledge,
    type Page,
    type Status,
    statuses,
} from "./library";

function dateKey(date: Date) {
    return [
        String(date.getFullYear()),
        String(date.getMonth() + 1).padStart(2, "0"),
        String(date.getDate()).padStart(2, "0"),
    ].join("-");
}

function initial(
    page: Page | undefined,
    kind: Kind,
    content: string,
    title: string
): Edit {
    return {
        title: page?.title ?? title,
        content: page?.content ?? content,
        current: page ? { id: page.id, version: page.version } : null,
        reconcile: page?.reconcile ?? null,
        metadata:
            page?.metadata?.status === "reviewed" || page?.metadata?.status === "chat"
                ? { ...page.metadata, status: "unverified", checked: null }
                : (page?.metadata ?? {
                      kind,
                      area: "Homelab",
                      status: "unverified",
                      private: false,
                      sources: [],
                      links: [],
                      checked: null,
                  }),
    };
}

/** Keep the opened version fixed even if the live catalogue changes under an editor.
 * @param props - Optional original and draft text, selectable related pages, and save navigation.
 * @returns A guarded Markdown editor with evidence and access controls.
 */
export function KnowledgeEditor({
    page,
    entries,
    kind = "wiki",
    content = "",
    title = "",
    onClose,
    onSaved,
}: {
    readonly page?: Page;
    readonly entries: Entry[];
    readonly kind?: Kind;
    readonly title?: string;
    readonly content?: string;
    readonly onClose: () => void;
    readonly onSaved: (id: string) => void;
}) {
    const [original] = useState(() => initial(page, kind, content, title));
    const [today] = useState(() => new Date());
    const [draft, setDraft] = useState(original);
    const [preview, setPreview] = useState(false);
    const meta = draft.metadata;
    const [keys, setKeys] = useState(() => meta.sources.map((_, i) => String(i)));
    const save = useOperation((edit: Edit) => knowledge.save.mutate(edit));
    const changed = JSON.stringify(draft) !== JSON.stringify(original);
    const release = page?.origin?.startsWith("docs/") && page.reconcile !== "removed";
    const raw = release || original.content.length > 32_000;
    const statusOptions = (Object.keys(statuses) as Status[])
        .filter((key) => key !== "reviewed" && key !== "chat")
        .map((value) => ({
            value,
            label:
                meta.kind === "decision" && value === "verified"
                    ? "Confirmed"
                    : statuses[value][0],
        }));
    const targets = entries.filter(
        (item) => item.id !== page?.id && (meta.private || (!!item.kind && !item.private))
    );
    const choices = targets.map((item) => ({
        value: item.id,
        label: item.title,
        detail: item.area ?? "Memory",
    }));
    for (const id of meta.links)
        if (!choices.some((item) => item.value === id))
            choices.push({ value: id, label: "Unavailable page", detail: "Remove link" });
    const areaNames = [
        ...new Set([
            ...areas,
            ...entries.flatMap((entry) => (entry.area ? [entry.area] : [])),
        ]),
    ];
    function update(change: Partial<Edit["metadata"]>) {
        setDraft({ ...draft, metadata: { ...meta, ...change } });
    }
    const needsEvidence = meta.status === "verified" && meta.sources.length === 0;
    const tooLarge = new TextEncoder().encode(JSON.stringify(draft)).length > 940_000;
    const invalid =
        !draft.title.trim() ||
        !draft.content.trim() ||
        !meta.area.trim() ||
        meta.links.length > 64 ||
        meta.sources.some((source) => !source.label.trim()) ||
        needsEvidence ||
        tooLarge ||
        (!changed && !!page && !page.reconcile);
    return (
        <RecordEditor
            kind="page"
            editing={!!page}
            dirty={changed}
            invalid={invalid}
            pending={save.isPending}
            error={save.error}
            onClose={onClose}
            onSave={async () => {
                const saved = await save.mutateAsync(draft);
                onSaved(saved.id);
            }}
        >
            <FormField label="Title">
                <Input
                    required
                    value={draft.title}
                    maxLength={160}
                    onChange={(event) =>
                        setDraft({ ...draft, title: event.target.value })
                    }
                />
            </FormField>
            <div className="grid min-w-0 gap-3 @min-[26rem]/record-editor:grid-cols-2">
                <FormField label="Collection">
                    <Select
                        value={meta.kind}
                        options={kindOptions}
                        disabled={!!release}
                        onChange={(value) => update({ kind: value })}
                    />
                </FormField>
                <FormField label="Area">
                    <Input
                        required
                        value={meta.area}
                        list="knowledge-areas"
                        maxLength={64}
                        onChange={(event) => update({ area: event.target.value })}
                    />
                    <datalist id="knowledge-areas">
                        {areaNames.map((area) => (
                            <option value={area} key={area} />
                        ))}
                    </datalist>
                </FormField>
            </div>
            {page?.reconcile && (
                <Notice tone="warning">
                    {release
                        ? "Saving chooses your text for this release. The previous page stays in history."
                        : "Saving keeps this page in Knowledge and ends release tracking."}
                </Notice>
            )}
            {page?.incoming && (
                <Button
                    variant="secondary"
                    size="sm"
                    icon={BookOpen}
                    onClick={() =>
                        setDraft({ ...draft, content: page.incoming ?? draft.content })
                    }
                >
                    Use release text
                </Button>
            )}
            {raw ? (
                <div className="space-y-2">
                    <div className="flex items-center justify-between gap-2">
                        <span className="text-sm font-medium">Markdown</span>
                        <Button
                            variant="secondary"
                            size="sm"
                            icon={preview ? CodeXml : Eye}
                            onClick={() => setPreview(!preview)}
                        >
                            {preview ? "Source" : "Preview"}
                        </Button>
                    </div>
                    {preview ? (
                        <Markdown externalImages="ask">{draft.content}</Markdown>
                    ) : (
                        <Textarea
                            aria-label="Markdown"
                            rows={18}
                            maxLength={500_000}
                            required
                            spellCheck={false}
                            className="w-full resize-y font-mono text-sm"
                            value={draft.content}
                            onChange={(event) =>
                                setDraft({ ...draft, content: event.target.value })
                            }
                        />
                    )}
                </div>
            ) : (
                <DashboardMarkdownField
                    label="Content"
                    maxLength={32_000}
                    externalImages="ask"
                    value={draft.content}
                    onChange={(value) => setDraft({ ...draft, content: value })}
                />
            )}
            {tooLarge && (
                <Notice tone="warning">
                    The encoded page exceeds 940 KB. Split it into smaller pages.
                </Notice>
            )}
            {!release && (
                <Switch
                    label="Only me"
                    description="Hide this page from agents and connected apps. Search by words only."
                    checked={meta.private}
                    onChange={(value) => update({ private: value })}
                />
            )}
            <MultiSelect
                label="Related pages"
                icon={Link2}
                placeholder="Choose pages"
                options={choices}
                value={meta.links}
                onChange={(links) => update({ links })}
            />
            {meta.links.length > 64 && (
                <Notice tone="warning">Choose at most 64 related pages.</Notice>
            )}
            <div className="grid min-w-0 gap-3 @min-[26rem]/record-editor:grid-cols-2">
                <FormField label="Status">
                    <Select
                        value={meta.status}
                        options={statusOptions}
                        onChange={(value) =>
                            update({
                                status: value,
                                checked:
                                    value === "verified" ? dateKey(new Date()) : null,
                            })
                        }
                    />
                </FormField>
                {meta.status === "verified" && (
                    <DatePicker
                        label="Checked on"
                        value={
                            meta.checked ? new Date(meta.checked + "T12:00:00") : today
                        }
                        onChange={(date) => update({ checked: dateKey(date) })}
                    />
                )}
            </div>
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="text-sm font-medium">Sources</span>
                <Button
                    icon={Plus}
                    size="sm"
                    variant="secondary"
                    disabled={meta.sources.length >= 32}
                    onClick={() => {
                        setKeys([...keys, crypto.randomUUID()]);
                        update({ sources: [...meta.sources, { label: "" }] });
                    }}
                >
                    Add source
                </Button>
            </div>
            {needsEvidence && (
                <Notice tone="warning">Add evidence before confirming this page.</Notice>
            )}
            {meta.sources.map((source, i) => (
                <KnowledgeSource
                    source={source}
                    position={i + 1}
                    key={keys[i]}
                    change={(next) =>
                        update({
                            sources: meta.sources.map((item, j) =>
                                i === j ? next : item
                            ),
                        })
                    }
                    remove={() => {
                        setKeys(keys.filter((_, j) => j !== i));
                        update({ sources: meta.sources.filter((_, j) => j !== i) });
                    }}
                />
            ))}
        </RecordEditor>
    );
}
