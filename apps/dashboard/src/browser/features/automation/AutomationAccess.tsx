import type { AutomationAccount } from "@homelab/contracts/operations";
import {
    Button,
    ConfirmDialog,
    DetailFacts,
    EmptyState,
    InventoryToolbar,
    listContinuation,
    queryRefresh,
    QueryStatus,
    ScrollList,
    useClock,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Cable, Plus } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { AutomationAccountCard, type AutomationAction } from "./AutomationAccountCard";
import { AutomationEditor } from "./AutomationEditor";
import { AutomationTokenDialog } from "./AutomationTokenDialog";
import { TokenRotationDialog } from "./TokenRotationDialog";

const confirmation = {
    revoke: { title: "Revoke this token?", label: "Revoke token" },
    disable: { title: "Disable this API account?", label: "Disable account" },
} as const;

/**
 * Manage scoped automation accounts inside Settings with the existing central step-up flow.
 * @returns Paginated account management, transient token presentation and explicit confirmations.
 */
export function AutomationAccess() {
    const [editor, setEditor] = useState<AutomationAccount | "new">();
    const [token, setToken] = useState<string>();
    const [rotation, setRotation] = useState<AutomationAccount>();
    const [action, setAction] = useState<Exclude<AutomationAction, { kind: "rotate" }>>();
    const inventory = useInfiniteQuery({
        queryKey: ["operations", "automation"],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.automation.list.query(pageParam ? { before: pageParam } : {}, { signal }),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        retry: false,
        ...queryRefresh("slow"),
    });
    const mutation = useOperation(
        async (input: Exclude<AutomationAction, { kind: "rotate" }>, signal) => {
            const reference = { id: input.account.id, version: input.account.version };
            if (input.kind === "revoke")
                return api.automation.revoke.mutate(
                    { ...reference, credentialId: input.credential.id },
                    { signal }
                );
            return api.automation.disable.mutate(reference, { signal });
        }
    );
    const [expanded, setExpanded] = useState(new Set<string>());
    const checkedAt = Math.max(inventory.dataUpdatedAt, useClock("minute").getTime());
    const rows =
        inventory.data?.pages.flatMap((page) =>
            page.accounts.map((account) => ({
                account,
                credentials: page.credentials.filter(
                    (credential) => credential.accountId === account.id
                ),
            }))
        ) ?? [];
    return (
        <>
            <InventoryToolbar
                title="API access"
                icon={Cable}
                primary={
                    <Button
                        aria-label="New API account"
                        icon={Plus}
                        size="sm"
                        className="@max-[19rem]/inventory-tools:size-11 @max-[19rem]/inventory-tools:p-0"
                        disabled={!inventory.data || inventory.isRefetchError}
                        onClick={() => setEditor("new")}
                    >
                        <span className="@max-[19rem]/inventory-tools:sr-only">
                            New account
                        </span>
                    </Button>
                }
            />
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                {!inventory.isFetchNextPageError && (
                    <QueryStatus
                        query={inventory}
                        label="Loading API accounts…"
                        source="API access"
                    />
                )}
                {inventory.isSuccess && rows.length === 0 && (
                    <EmptyState
                        icon={Cable}
                        title="No API accounts"
                        description="Create an account to grant a script or service limited access."
                    />
                )}
            </div>
            {inventory.data && rows.length > 0 && (
                <ScrollList
                    label="API accounts"
                    framed
                    className="rounded-none border-0 bg-transparent"
                    rows={rows}
                    getKey={(row) => row.account.id}
                    continuation={listContinuation(
                        inventory,
                        "Loading more accounts…",
                        "next"
                    )}
                    renderItem={({ account, credentials }) => (
                        <AutomationAccountCard
                            key={account.id}
                            account={account}
                            credentials={credentials}
                            checkedAt={checkedAt}
                            stale={inventory.isRefetchError}
                            expanded={expanded.has(account.id)}
                            onToggle={() =>
                                setExpanded((open) => {
                                    const next = new Set(open);
                                    if (next.has(account.id)) next.delete(account.id);
                                    else next.add(account.id);
                                    return next;
                                })
                            }
                            onEdit={() => setEditor(account)}
                            onAction={(next) =>
                                next.kind === "rotate"
                                    ? setRotation(next.account)
                                    : setAction(next)
                            }
                        />
                    )}
                />
            )}
            {editor && (
                <AutomationEditor
                    key={editor === "new" ? "new" : editor.id + ":" + editor.version}
                    {...(editor === "new" ? {} : { account: editor })}
                    available={inventory.data?.pages[0]?.availableCapabilities ?? []}
                    onClose={() => setEditor(undefined)}
                    onToken={setToken}
                />
            )}
            {token && (
                <AutomationTokenDialog
                    token={token}
                    onClose={() => setToken(undefined)}
                />
            )}
            {rotation && (
                <TokenRotationDialog
                    account={rotation}
                    onClose={() => setRotation(undefined)}
                    onToken={(value) => {
                        setRotation(undefined);
                        setToken(value);
                    }}
                />
            )}
            {action && (
                <ConfirmDialog
                    title={confirmation[action.kind].title}
                    description="Affected clients will lose API access. Your browser session is not affected."
                    confirmLabel={confirmation[action.kind].label}
                    variant="danger"
                    onClose={() => setAction(undefined)}
                    onConfirm={async () => {
                        await mutation.mutateAsync(action);
                        setAction(undefined);
                    }}
                >
                    <DetailFacts
                        items={[
                            { label: "Account", value: action.account.label },
                            ...(action.kind === "revoke"
                                ? [{ label: "Token ID", value: action.credential.prefix }]
                                : []),
                        ]}
                    />
                </ConfirmDialog>
            )}
        </>
    );
}
