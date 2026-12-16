import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Badge,
    Button,
    Card,
    EmptyState,
    ErrorNotice,
    formatDateTime,
    IconButton,
    QueryStatus,
    SearchInput,
    Select,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import {
    ChevronDown,
    ChevronRight,
    History,
    Inbox,
    MailOpen,
    PenLine,
    RefreshCw,
    ShieldCheck,
    Star,
} from "lucide-react";
import { useEffect, useState } from "react";

import { api, requiresStepUp } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { MailComposer } from "./MailComposer";
import { MailHistory } from "./MailHistory";
import { MailThread } from "./MailThread";

type Browse = ToolContracts["mira_mail_browse"];
type Folder = Browse["input"]["folder"];
type Row = Browse["output"]["messages"][number];
type Cursor = { inboxId: string; cursor: string };
const folders = [
    { value: "inbox", label: "Inbox" },
    { value: "unread", label: "Unread" },
    { value: "starred", label: "Starred" },
    { value: "important", label: "Important" },
    { value: "sent", label: "Sent" },
    { value: "all", label: "All mail" },
] as const;

/** Read the active mailbox with a cursor bound to its account and filters.
 * @returns The folder, matching messages and at most one open reader or editor.
 */
export function MailInbox() {
    const [folder, setFolder] = useState<Folder>("inbox");
    const [search, setSearch] = useState("");
    const [subject, setSubject] = useState("");
    const [panel, setPanel] = useState<"compose" | "history" | Row>();
    useEffect(() => {
        const timer = setTimeout(() => setSubject(search.trim()), 300);
        return () => clearTimeout(timer);
    }, [search]);
    const filter = { folder, subject: subject || null };
    const query = useInfiniteQuery({
        queryKey: ["operations", "mailbox", filter],
        gcTime: 0,
        retry: false,
        initialPageParam: undefined as Cursor | undefined,
        queryFn: ({ signal, pageParam }) =>
            api.mira.mail.browse.query({ ...filter, ...pageParam }, { signal }),
        getNextPageParam: (page, _pages, _last, params) =>
            page.nextCursor && !params.some((p) => p?.cursor === page.nextCursor)
                ? { inboxId: page.inboxId, cursor: page.nextCursor }
                : undefined,
        refetchInterval: (queryState) =>
            queryState.state.error ||
            panel ||
            (queryState.state.data?.pages.length ?? 0) > 1
                ? false
                : 30_000,
    });
    const verify = useOperation((_: undefined, signal) =>
        api.mira.mail.browse.query(filter, { signal })
    );
    const mailbox = query.data?.pages[0]?.inboxId;
    const seen = new Set<string>();
    const rows =
        query.data?.pages
            .flatMap((p) => p.messages)
            .filter((row) => {
                if (seen.has(row.threadId)) return false;
                seen.add(row.threadId);
                return true;
            }) ?? [];
    const reset = () => setPanel(undefined);
    const locked = requiresStepUp(query.error);
    return (
        <>
            <Card className="@container/mail">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex min-w-0 flex-[1_1_14rem] items-center gap-2 text-sm font-medium text-primary-200">
                        <Inbox
                            aria-hidden="true"
                            size={17}
                            className="shrink-0 text-accent-300"
                        />
                        <bdi className="wrap-anywhere">{mailbox ?? "Mailbox"}</bdi>
                    </div>
                    <div className="ml-auto flex items-center gap-2">
                        <IconButton
                            label="Delivery history"
                            icon={History}
                            onClick={() => setPanel("history")}
                            disabled={!query.isSuccess}
                        />
                        <IconButton
                            label="Refresh mail"
                            icon={RefreshCw}
                            busy={query.isFetching && !query.isFetchingNextPage}
                            onClick={() => void query.refetch()}
                        />
                        <Button
                            icon={PenLine}
                            size="sm"
                            disabled={!query.isSuccess}
                            onClick={() => setPanel("compose")}
                        >
                            Compose
                        </Button>
                    </div>
                </div>
                <div className="mt-3 grid min-w-0 gap-2 @min-[25rem]/mail:grid-cols-[10rem_1fr]">
                    <Select<Folder>
                        label="Folder"
                        icon={Inbox}
                        options={folders}
                        value={folder}
                        onChange={(value) => {
                            setFolder(value);
                            reset();
                        }}
                    />
                    <SearchInput
                        label="Search mail by subject"
                        placeholder="Search subjects…"
                        maxLength={200}
                        value={search}
                        onChange={(value) => {
                            setSearch(value);
                            reset();
                        }}
                    />
                </div>
                <div className="mt-4">
                    {locked ? (
                        <div className="space-y-3">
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
                        <QueryStatus query={query} label="Loading mail…" />
                    )}
                    {query.isSuccess && (
                        <>
                            {rows.length === 0 && (
                                <EmptyState
                                    icon={MailOpen}
                                    title={
                                        subject
                                            ? "No matching conversations"
                                            : "No messages here"
                                    }
                                    {...(query.hasNextPage
                                        ? {
                                              description:
                                                  "More messages are available on the next page.",
                                          }
                                        : {})}
                                />
                            )}
                            <div
                                key={folder + subject}
                                className="-mx-4 max-h-[min(65dvh,48rem)] overflow-y-auto overscroll-contain sm:-mx-5"
                            >
                                <ul className="divide-y divide-primary-700/70">
                                    {rows.map((row) => (
                                        <li key={row.threadId}>
                                            <button
                                                type="button"
                                                onClick={() => setPanel(row)}
                                                aria-current={
                                                    typeof panel === "object" &&
                                                    panel.threadId === row.threadId
                                                        ? true
                                                        : undefined
                                                }
                                                className="group flex w-full items-center gap-3 px-4 py-3 text-left transition-colors hover:bg-primary-800/60 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-current:bg-accent-500/10 sm:px-5"
                                            >
                                                <span className="min-w-0 flex-1 space-y-1">
                                                    <span className="flex flex-wrap items-center gap-x-3 gap-y-1">
                                                        <span className="flex min-w-0 flex-[1_1_14rem] items-center gap-2 text-sm text-primary-300">
                                                            {row.unread && (
                                                                <Badge
                                                                    className="shrink-0"
                                                                    tone="info"
                                                                >
                                                                    Unread
                                                                </Badge>
                                                            )}
                                                            {row.starred && (
                                                                <Star
                                                                    size={14}
                                                                    aria-label="Starred"
                                                                    className="shrink-0 fill-current text-amber-300"
                                                                />
                                                            )}
                                                            <bdi className="truncate">
                                                                {row.sent
                                                                    ? "To " +
                                                                      (row.to.join(
                                                                          ", "
                                                                      ) || "recipients")
                                                                    : row.from}
                                                            </bdi>
                                                        </span>
                                                        <time
                                                            dateTime={row.timestamp}
                                                            className="text-xs text-primary-400 tabular-nums"
                                                        >
                                                            {formatDateTime(
                                                                row.timestamp
                                                            )}
                                                        </time>
                                                    </span>
                                                    <bdi className="line-clamp-2 text-sm font-semibold wrap-anywhere">
                                                        {row.subject || "(No subject)"}
                                                    </bdi>
                                                    {row.preview && (
                                                        <bdi className="line-clamp-2 text-sm wrap-anywhere text-primary-400 @min-[33rem]/mail:line-clamp-1">
                                                            {row.preview}
                                                        </bdi>
                                                    )}
                                                </span>
                                                <ChevronRight
                                                    size={16}
                                                    aria-hidden="true"
                                                    className="shrink-0 text-primary-400 transition-transform group-hover:translate-x-0.5 group-hover:text-accent-300"
                                                />
                                            </button>
                                        </li>
                                    ))}
                                </ul>
                                {query.hasNextPage && (
                                    <div className="flex justify-center pt-3">
                                        <Button
                                            icon={ChevronDown}
                                            variant="secondary"
                                            busy={query.isFetchingNextPage}
                                            disabled={
                                                query.isFetching &&
                                                !query.isFetchingNextPage
                                            }
                                            onClick={() => void query.fetchNextPage()}
                                        >
                                            Load more
                                        </Button>
                                    </div>
                                )}
                            </div>
                        </>
                    )}
                </div>
            </Card>
            {mailbox && query.isSuccess && panel === "compose" && (
                <MailComposer inboxId={mailbox} onClose={reset} />
            )}
            {mailbox && query.isSuccess && panel === "history" && (
                <MailHistory onClose={reset} />
            )}
            {mailbox && query.isSuccess && typeof panel === "object" && (
                <MailThread
                    key={panel.threadId}
                    inboxId={mailbox}
                    threadId={panel.threadId}
                    title={panel.subject || "(No subject)"}
                    onClose={reset}
                />
            )}
        </>
    );
}
