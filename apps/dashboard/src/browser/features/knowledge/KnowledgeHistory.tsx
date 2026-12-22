import {
    Button,
    ConfirmDialog,
    EmptyState,
    formatDateTimeParts,
    Notice,
    QueryStatus,
    Select,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { History, RotateCcw } from "lucide-react";
import { useState } from "react";

import { ChatDiffPreview } from "../mira/ChatDiffPreview";
import { useOperation } from "../operations/useOperation";
import { changedFields, pageDiff } from "./document";
import { baseKey, knowledge, type Library, type Page } from "./library";

/** Compare a previous version with today's text. Restoring creates a new revision.
 * @param props - Current record and a return action after restoration.
 * @returns A bounded patch and a version-checked restore confirmation.
 */
export function KnowledgeHistory({
    page,
    index,
    done,
}: {
    readonly page: Page;
    readonly index: Library;
    readonly done: () => void;
}) {
    const [version, setVersion] = useState<number>();
    const [confirm, setConfirm] = useState(false);
    const history = useInfiniteQuery({
        queryKey: [...baseKey, "history", page.id, page.version],
        initialPageParam: null as number | null,
        queryFn: ({ signal, pageParam }) =>
            knowledge.history.query({ id: page.id, before: pageParam }, { signal }),
        getNextPageParam: (batch) => batch.nextCursor,
    });
    const versions = history.data?.pages.flatMap((batch) => batch.rows) ?? [];
    const target = versions.find((v) => version === v.version) ?? versions[0];
    const before = useQuery({
        queryKey: [...baseKey, "revision", page.id, target?.version],
        enabled: !!target,
        queryFn: ({ signal }) =>
            knowledge.view.query({ id: page.id, revision: target!.version }, { signal }),
    });
    const diff = before.data ? pageDiff(before.data, page) : "";
    const changes = before.data ? changedFields(before.data, page, index) : [];
    const wasPrivate = before.data?.metadata?.private && !page.metadata?.private;
    const canRestore = diff || changes.some((row) => row.label !== "Visibility");
    const restore = useOperation((revision: number) =>
        knowledge.restore.mutate({
            current: { id: page.id, version: page.version },
            revision,
        })
    );
    return (
        <div className="space-y-4">
            <QueryStatus query={history} label="Loading versions…" />
            {history.isSuccess && !target && (
                <EmptyState title="No previous versions" icon={History} />
            )}
            {target && (
                <>
                    <Select
                        label="Compare with"
                        value={String(target.version)}
                        onChange={(value) => setVersion(Number(value))}
                        options={versions.map((row) => ({
                            value: String(row.version),
                            label: [
                                "v" + row.version,
                                row.editor,
                                ...formatDateTimeParts(row.updatedAt),
                            ].join(" · "),
                        }))}
                    />
                    {history.hasNextPage && (
                        <Button
                            icon={History}
                            size="sm"
                            variant="secondary"
                            busy={history.isFetchingNextPage}
                            onClick={() => void history.fetchNextPage()}
                        >
                            Earlier revisions
                        </Button>
                    )}
                    <QueryStatus query={before} label="Loading changes…" />
                    {diff && (
                        <ChatDiffPreview
                            key={target.version + "-" + page.version}
                            text={diff}
                            truncated={false}
                        />
                    )}
                    {changes.length > 0 && (
                        <dl className="divide-y divide-primary-700 rounded-xl border border-primary-700 bg-surface-card text-sm">
                            {changes.map((row) => (
                                <div
                                    key={row.label}
                                    className="space-y-1 p-3 wrap-anywhere"
                                >
                                    <dt className="text-xs font-medium text-primary-400">
                                        {row.label}
                                    </dt>
                                    <dd className="whitespace-pre-line">
                                        <del className="text-primary-400">{row.from}</del>
                                        {" → "}
                                        <ins className="text-primary-100 no-underline">
                                            {row.to}
                                        </ins>
                                    </dd>
                                </div>
                            ))}
                        </dl>
                    )}
                    {before.data && changes.length === 0 && !diff && (
                        <EmptyState message="This version matches the current page." />
                    )}
                    {wasPrivate && (
                        <Notice tone="warning">
                            Set this page to Only me before restoring private content.
                        </Notice>
                    )}
                    {canRestore && !wasPrivate && !page.reconcile && (
                        <Button
                            className="w-full"
                            icon={RotateCcw}
                            variant="secondary"
                            onClick={() => setConfirm(true)}
                        >
                            Restore v{target.version}
                        </Button>
                    )}
                    {confirm && (
                        <ConfirmDialog
                            title={"Restore version " + target.version + "?"}
                            variant="primary"
                            description="The current content will remain in history. Visibility stays unchanged."
                            confirmLabel="Restore version"
                            onClose={() => setConfirm(false)}
                            onConfirm={async () => {
                                await restore.mutateAsync(target.version);
                                setConfirm(false);
                                done();
                            }}
                        />
                    )}
                </>
            )}
        </div>
    );
}
