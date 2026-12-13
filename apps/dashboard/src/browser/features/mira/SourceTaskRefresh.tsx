import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ActionGroup, Button, ErrorNotice, queryRefresh } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { ArrowRight } from "lucide-react";
import { useRef } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/** Offer the new upstream targets in the task and its linked chat after a version changes.
 * @returns The exact versions the operator can accept and resume, or no controls for current tasks.
 */
export function SourceTaskRefresh({
    id,
    taskVersion,
}: {
    readonly id: string;
    readonly taskVersion?: number;
}) {
    const offer = useQuery({
        queryKey: ["operations", "mira", "task", id, "sourceRefresh"],
        queryFn: ({ signal }) => api.mira.tasks.sourceRefresh.query({ id }, { signal }),
        ...queryRefresh("normal"),
        retry: false,
    });
    const previousPress = useRef<{ selection: string; requestId: string } | null>(null);
    const accept = useOperation(
        (input: Omit<ToolContracts["mira_source_accept"]["input"], "id">, signal) =>
            api.mira.tasks.acceptSourceRefresh.mutate({ id, ...input }, { signal })
    );
    const review = offer.data;
    if (
        !review ||
        offer.isError ||
        (taskVersion !== undefined && taskVersion !== review.version)
    )
        return null;
    function continueWith(version: number, key: string) {
        const selection = `${id}:${version}:${key}`;
        if (previousPress.current?.selection !== selection)
            previousPress.current = { selection, requestId: crypto.randomUUID() };
        accept.mutate({ version, key, requestId: previousPress.current.requestId });
    }
    return (
        <section
            aria-label="Updated source versions"
            className="grid min-w-0 grid-cols-1 gap-2 rounded-lg border border-primary-700 bg-surface-card p-3 text-sm wrap-anywhere"
        >
            <p className="font-medium text-primary-100">
                Updated versions for task #{review.number}
            </p>
            <ul className="space-y-1 text-primary-300">
                {review.previous.map((item) => {
                    const target = review.next.find(
                        (row) => row.dependency === item.dependency
                    );
                    return (
                        <li key={item.dependency}>
                            {item.name} · {item.available}
                            {target && target.available !== item.available
                                ? ` → ${target.available}`
                                : ""}
                            {target
                                ? ` (installed ${target.pinned})`
                                : " · already installed"}
                        </li>
                    );
                })}
            </ul>
            {accept.error && <ErrorNotice error={accept.error} />}
            <ActionGroup stretch={false}>
                <Button
                    icon={ArrowRight}
                    busy={accept.isPending}
                    onClick={() => continueWith(review.version, review.key)}
                >
                    Use versions and continue
                </Button>
            </ActionGroup>
        </section>
    );
}
