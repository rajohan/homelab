import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { MiraSwitch } from "@homelab/contracts/mira";
import {
    Button,
    EmptyState,
    IconButton,
    isCancellation,
    listContinuation,
    QueryStatus,
    ScrollList,
    Select,
    Toast,
} from "@homelab/ui";
import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";
import {
    Archive,
    Bot,
    Flag,
    History,
    Inbox,
    Mail,
    MailOpen,
    Mails,
    PenLine,
    RefreshCw,
    Send,
    ShieldCheck,
    Star,
    Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { api, requiresStepUp } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";
import { ViewSearch } from "../operator/ViewSearch";
import { MailAgentAccess } from "./MailAgentAccess";
import { MailComposer } from "./MailComposer";
import { MailHistory } from "./MailHistory";
import { MailRow, type MailRowData } from "./MailRow";
import { MailThread } from "./MailThread";
import { useMailActions } from "./useMailActions";

type Browse = ToolContracts["mira_mail_browse"]["input"];
type Folder = Browse["folder"];
type Cursor = { inboxId: string; cursor: string };
const folders = [
    { value: "inbox", label: "Inbox", icon: Inbox },
    { value: "unread", label: "Unread", icon: Mail },
    { value: "starred", label: "Starred", icon: Star },
    { value: "important", label: "Important", icon: Flag },
    { value: "sent", label: "Sent", icon: Send },
    { value: "archive", label: "Archive", icon: Archive },
    { value: "all", label: "All mail", icon: Mails },
    { value: "trash", label: "Trash", icon: Trash2 },
] as const;
/** Browse the bound mailbox with one scroll owner and one active reader or composer.
 * @param props - The owner's versioned permission for agents to organize incoming mail.
 * @returns A searchable conversation list with message-level actions and delivery receipts.
 */
export function MailInbox({
    management,
}: {
    readonly management: MiraSwitch | undefined;
}) {
    const identity = useIdentityClient();
    const client = useQueryClient();
    const opening = useRef(true);
    const [folder, setFolder] = useState<Folder>("inbox");
    const [search, setSearch] = useState("");
    const [term, setTerm] = useState("");
    const [panel, setPanel] = useState<"compose" | "history" | MailRowData>();
    useEffect(() => {
        const timer = setTimeout(() => setTerm(search.trim()), 300);
        return () => clearTimeout(timer);
    }, [search]);
    const activeFolder = term ? "all" : folder;
    const filter = { folder: activeFolder, search: term || null };
    const query = useInfiniteQuery({
        queryKey: ["operations", "mail", "mailbox", filter],
        gcTime: 0,
        retry: false,
        initialPageParam: undefined as Cursor | undefined,
        queryFn: async ({ signal, pageParam }) => {
            const read = (request: AbortSignal) =>
                api.mira.mail.browse.query(
                    { ...filter, ...pageParam },
                    { signal: request }
                );
            // Only opening Mail or an explicit retry may interrupt the operator.
            // Polling, pagination and focus refreshes never start a new prompt.
            if (pageParam || !opening.current) return read(signal);
            try {
                const page = await identity.verifiedOperation(
                    (session) => read(AbortSignal.any([signal, session])),
                    requiresStepUp,
                    signal
                );
                const unread = ["operations", "mail", "unread"];
                if (requiresStepUp(client.getQueryState(unread)?.error))
                    void client.invalidateQueries({ queryKey: unread });
                return page;
            } finally {
                if (!signal.aborted) opening.current = false;
            }
        },
        getNextPageParam: (page, _pages, _last, params) =>
            page.nextCursor && !params.some((p) => p?.cursor === page.nextCursor)
                ? { inboxId: page.inboxId, cursor: page.nextCursor }
                : undefined,
        refetchInterval: (state) =>
            state.state.error || panel || (state.state.data?.pages.length ?? 0) > 1
                ? false
                : 30_000,
    });
    const locked = requiresStepUp(query.error) || isCancellation(query.error);
    function refresh() {
        if (query.isFetching) return;
        opening.current = true;
        void query.refetch();
    }
    const first = locked ? undefined : query.data?.pages[0];
    const mailbox = first?.inboxId;
    const ready = !locked && (query.isSuccess || query.isFetchNextPageError);
    const reset = () => setPanel(undefined);
    const { controls, toast, dismiss } = useMailActions(
        mailbox,
        !!first?.canOrganize && ready,
        (id, action) => {
            if (
                typeof panel === "object" &&
                panel.messageId === id &&
                (action === "trash" ||
                    action === "restore" ||
                    activeFolder === "inbox" ||
                    activeFolder === "archive")
            )
                reset();
        }
    );
    const seen = new Set<string>();
    // List conversations once. Trashed messages are recovered individually.
    const rows =
        query.data?.pages
            .flatMap((p) => p.messages)
            .filter((row) => {
                const key = row.trashed ? row.messageId : row.threadId;
                if (seen.has(key)) return false;
                seen.add(key);
                return true;
            }) ?? [];
    const selected =
        folders.find((option) => option.value === activeFolder) ?? folders[0];
    return (
        <>
            <div className="section-frame @container/mail flex min-h-0 min-w-0 flex-1 flex-col overflow-clip rounded-xl border border-primary-700 bg-surface-panel">
                <div className="grid shrink-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-2 border-b border-primary-700 bg-surface-heading p-3 @min-[28rem]/mail:grid-cols-[9.5rem_minmax(0,1fr)_auto_auto] @min-[28rem]/mail:px-5">
                    <div className="flex min-w-0 items-center gap-2 text-sm font-medium text-primary-200 @min-[28rem]/mail:col-span-2">
                        {mailbox &&
                        management &&
                        (first?.canOrganize || management.enabled) ? (
                            <MailAgentAccess
                                key={mailbox}
                                inboxId={mailbox}
                                control={management}
                                canOrganize={!!first?.canOrganize && ready}
                            />
                        ) : (
                            <>
                                <Bot
                                    size={18}
                                    aria-hidden="true"
                                    className="shrink-0 text-accent-300 @max-[19rem]/mail:hidden"
                                />
                                <bdi title={mailbox} className="truncate">
                                    {mailbox ?? "Mailbox"}
                                </bdi>
                            </>
                        )}
                    </div>
                    <div className="flex justify-end gap-1">
                        <IconButton
                            label="Delivery history"
                            icon={History}
                            disabled={!ready}
                            onClick={() => setPanel("history")}
                        />
                        <IconButton
                            label="Refresh mail"
                            icon={RefreshCw}
                            busy={query.isFetching && !query.isFetchingNextPage}
                            disabled={query.isFetchingNextPage}
                            onClick={refresh}
                        />
                    </div>
                    <Select<Folder>
                        label="Folder"
                        icon={selected.icon}
                        options={folders}
                        value={activeFolder}
                        className="row-start-2 @max-[19rem]/mail:gap-1 @max-[19rem]/mail:px-2 @max-[19rem]/mail:[&>svg:first-child]:hidden"
                        onChange={(value) => {
                            setSearch("");
                            setTerm("");
                            setFolder(value);
                            reset();
                        }}
                    />
                    <Button
                        icon={PenLine}
                        className="justify-self-end @max-[19rem]/mail:gap-1 @max-[19rem]/mail:px-2 @min-[28rem]/mail:col-start-4 @min-[28rem]/mail:row-start-1"
                        size="field"
                        disabled={!ready}
                        onClick={() => setPanel("compose")}
                    >
                        Compose
                    </Button>
                    <ViewSearch
                        views={{
                            section: "mail",
                            criteria: {
                                // Searching spans every folder except Trash. Never
                                // describe or reapply it as a folder-only search.
                                value: { folder: search.trim() ? "all" : folder },
                                prepare(fields, text) {
                                    const target = folders.find(
                                        (item) => item.value === fields.folder
                                    );
                                    if (
                                        !target ||
                                        Object.keys(fields).length !== 1 ||
                                        (text.trim() && target.value !== "all")
                                    )
                                        return;
                                    return () => {
                                        setFolder(target.value);
                                        setSearch(text);
                                        setTerm(text.trim());
                                        reset();
                                    };
                                },
                            },
                        }}
                        className="col-span-full min-w-0 @min-[28rem]/mail:col-span-3"
                        label="Search all mail"
                        placeholder="Search mail…"
                        maxLength={200}
                        value={search}
                        onChange={(value) => {
                            setSearch(value);
                            reset();
                        }}
                    />
                </div>
                <section
                    aria-label="Mailbox"
                    data-ui="section-body"
                    tabIndex={0}
                    className="scroll-anchor-boundary flex-1 overflow-y-auto overscroll-contain focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400"
                >
                    {locked ? (
                        <div className="flex justify-center p-4">
                            <Button
                                icon={ShieldCheck}
                                busy={query.isFetching}
                                onClick={refresh}
                            >
                                Verify to read mail
                            </Button>
                        </div>
                    ) : (
                        !query.isFetchNextPageError && (
                            <div className="p-3 empty:hidden">
                                <QueryStatus query={query} label="Loading mail…" />
                            </div>
                        )
                    )}
                    {ready &&
                        (rows.length === 0 && !query.hasNextPage ? (
                            <div className="p-3">
                                <EmptyState
                                    icon={MailOpen}
                                    title={
                                        term
                                            ? "No matching conversations"
                                            : "No messages here"
                                    }
                                />
                            </div>
                        ) : (
                            <ScrollList
                                key={JSON.stringify(filter)}
                                label={selected.label}
                                rows={rows}
                                triggerPrefix="mail"
                                getKey={(row) => row.messageId}
                                itemClassName="pb-0"
                                renderItem={(row) => (
                                    <MailRow
                                        row={row}
                                        controls={controls}
                                        active={
                                            typeof panel === "object" &&
                                            panel.messageId === row.messageId
                                        }
                                        onOpen={() => setPanel(row)}
                                    />
                                )}
                                continuation={listContinuation(
                                    query,
                                    "Loading more messages…",
                                    "next"
                                )}
                            />
                        ))}
                </section>
            </div>
            {mailbox && panel === "compose" && (
                <MailComposer inboxId={mailbox} onClose={reset} />
            )}
            {mailbox && panel === "history" && <MailHistory onClose={reset} />}
            {mailbox && typeof panel === "object" && (
                <MailThread
                    key={panel.messageId}
                    inboxId={mailbox}
                    selected={panel}
                    controls={controls}
                    onClose={reset}
                />
            )}
            {toast &&
                createPortal(<Toast toast={toast} onDismiss={dismiss} />, document.body)}
        </>
    );
}
