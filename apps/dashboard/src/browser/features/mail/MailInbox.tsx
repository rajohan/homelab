import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Button,
    EmptyState,
    ErrorNotice,
    IconButton,
    listContinuation,
    QueryStatus,
    ScrollList,
    SearchInput,
    SectionContent,
    Select,
    Toast,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import {
    Archive,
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
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";

import { api, requiresStepUp } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MailComposer } from "./MailComposer";
import { MailHistory } from "./MailHistory";
import { MailRow, type MailRowData } from "./MailRow";
import { MailThread } from "./MailThread";
import { useMailActions } from "./useMailActions";

type Browse = ToolContracts["mira_mail_browse"]["input"];
type Folder = Browse["folder"];
type SearchBy = NonNullable<Browse["searchBy"]>;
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
const fields = [
    { value: "subject", label: "Subject" },
    { value: "from", label: "From" },
    { value: "to", label: "To" },
] as const;

/** Browse the bound mailbox with one scroll owner and one active reader or composer.
 * @returns A searchable conversation list with message-level actions and delivery receipts.
 */
export function MailInbox() {
    const [folder, setFolder] = useState<Folder>("inbox");
    const [search, setSearch] = useState("");
    const [term, setTerm] = useState("");
    const [searchBy, setSearchBy] = useState<SearchBy>("subject");
    const [panel, setPanel] = useState<"compose" | "history" | MailRowData>();
    useEffect(() => {
        const timer = setTimeout(() => setTerm(search.trim()), 300);
        return () => clearTimeout(timer);
    }, [search]);
    const filter = { folder, search: term || null, searchBy };
    const query = useInfiniteQuery({
        queryKey: ["operations", "mail", "mailbox", filter],
        gcTime: 0,
        retry: false,
        initialPageParam: undefined as Cursor | undefined,
        queryFn: ({ signal, pageParam }) =>
            api.mira.mail.browse.query({ ...filter, ...pageParam }, { signal }),
        getNextPageParam: (page, _pages, _last, params) =>
            page.nextCursor && !params.some((p) => p?.cursor === page.nextCursor)
                ? { inboxId: page.inboxId, cursor: page.nextCursor }
                : undefined,
        refetchInterval: (state) =>
            state.state.error || panel || (state.state.data?.pages.length ?? 0) > 1
                ? false
                : 30_000,
    });
    const verify = useOperation((_: undefined, signal) =>
        api.mira.mail.browse.query(filter, { signal })
    );
    const locked = requiresStepUp(query.error);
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
                    folder === "inbox" ||
                    folder === "archive")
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
    const selected = folders.find((f) => f.value === folder) ?? folders[0];
    const fieldLabel = { subject: "subject", from: "sender", to: "recipient" }[searchBy];
    const hint = {
        subject: "Search subjects…",
        from: "Search senders…",
        to: "Search recipients…",
    }[searchBy];
    return (
        <>
            <SectionContent label="Mailbox">
                <div className="@container/mail">
                    <div className="space-y-3 border-b border-primary-700 bg-surface-panel p-3 @min-[28rem]/mail:px-5">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex min-w-0 flex-[1_1_13rem] items-center gap-2 text-sm font-medium text-primary-200">
                                <Inbox
                                    size={18}
                                    aria-hidden="true"
                                    className="shrink-0 text-accent-300"
                                />
                                <bdi className="wrap-anywhere">
                                    {mailbox ?? "Mailbox"}
                                </bdi>
                            </div>
                            <div className="ms-auto flex min-w-0 items-center gap-1 @max-[28rem]/mail:w-full">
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
                                    onClick={() => void query.refetch()}
                                />
                                <Button
                                    icon={PenLine}
                                    size="sm"
                                    className="ms-auto"
                                    disabled={!ready}
                                    onClick={() => setPanel("compose")}
                                >
                                    Compose
                                </Button>
                            </div>
                        </div>
                        <div className="grid min-w-0 grid-cols-2 gap-2 @min-[32rem]/mail:grid-cols-[9.5rem_7.5rem_minmax(0,1fr)]">
                            <Select<Folder>
                                label="Folder"
                                className="@max-[21rem]/mail:gap-1 @max-[21rem]/mail:px-2 @max-[21rem]/mail:[&>svg:first-child]:hidden"
                                icon={selected.icon}
                                options={folders}
                                value={folder}
                                onChange={(value) => {
                                    setFolder(value);
                                    reset();
                                }}
                            />
                            <Select<SearchBy>
                                label="Search by"
                                className="@max-[21rem]/mail:gap-1 @max-[21rem]/mail:px-2"
                                options={fields}
                                value={searchBy}
                                onChange={(field) => {
                                    setSearchBy(field);
                                    reset();
                                }}
                            />
                            <SearchInput
                                className="col-span-full @min-[32rem]/mail:col-auto"
                                label={"Search mail by " + fieldLabel}
                                placeholder={hint}
                                maxLength={200}
                                value={search}
                                onChange={(value) => {
                                    setSearch(value);
                                    reset();
                                }}
                            />
                        </div>
                    </div>
                    {locked ? (
                        <div className="space-y-3 p-3">
                            <EmptyState
                                title="Unlock mail"
                                icon={ShieldCheck}
                                description="Verify your identity to read this mailbox."
                                action={
                                    <Button
                                        icon={ShieldCheck}
                                        busy={verify.isPending}
                                        onClick={() => verify.mutate(undefined)}
                                    >
                                        Verify
                                    </Button>
                                }
                            />
                            {verify.error && <ErrorNotice error={verify.error} />}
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
                </div>
            </SectionContent>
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
