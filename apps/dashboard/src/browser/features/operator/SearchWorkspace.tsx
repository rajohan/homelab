import { Modal, SearchInput } from "@homelab/ui";
import {
    ArrowRight,
    CircleAlert,
    CornerDownLeft,
    LayoutGrid,
    ListFilter,
    LoaderCircle,
    Search,
    SearchX,
} from "lucide-react";
import { type KeyboardEvent, useRef, useState } from "react";

import { useWorkspaceSearch } from "./useWorkspaceSearch";

/** Navigate by keyboard or pointer without activating results as the search updates.
 * @returns A global search dialog which always leaves the last choice to the operator. */
export default function SearchWorkspace({ close }: { readonly close: () => void }) {
    const [input, setInput] = useState("");
    const area = useRef<HTMLDivElement>(null);
    const { results, failed, loading } = useWorkspaceSearch(input);
    const move = (event: KeyboardEvent<HTMLInputElement | HTMLButtonElement>) => {
        if (
            event.nativeEvent.isComposing ||
            event.ctrlKey ||
            event.altKey ||
            event.metaKey ||
            event.shiftKey
        )
            return;
        const buttons = [
            ...(area.current?.querySelectorAll<HTMLButtonElement>("[data-result]") ?? []),
        ];
        const input = area.current?.querySelector("input");
        if (!input) return;
        if (event.key === "Enter" && event.target === input) {
            event.preventDefault();
            if (results[0]?.key !== "ask" && !loading) buttons[0]?.click();
            else buttons[0]?.focus();
            return;
        }
        if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
        event.preventDefault();
        const list = [input, ...buttons];
        const index = list.indexOf(event.currentTarget);
        list[
            (Math.max(0, index) + list.length + (event.key === "ArrowUp" ? -1 : 1)) %
                list.length
        ]?.focus();
    };
    const pages = !input.trim();
    const count = results.at(-1)?.key === "ask" ? results.length - 1 : results.length;
    const canOpen = count > 0 && !loading;
    const unavailable = failed.length > 0;
    const empty = !count && !loading && !unavailable;
    let Status = ListFilter;
    let summary = count === 1 ? "1 match" : count + " matches";
    if (unavailable) {
        Status = CircleAlert;
        summary = "Unavailable · " + failed.join(", ");
    } else if (loading) {
        Status = LoaderCircle;
        summary = "Searching…";
    } else if (pages) {
        Status = LayoutGrid;
        summary = "Pages";
    } else if (count === 0) {
        Status = SearchX;
        summary = "No matches";
    }
    return (
        <Modal title="Search dashboard" icon={Search} onClose={close}>
            <div
                ref={area}
                className="flex h-[min(30rem,max(12rem,calc(var(--visual-height,100dvh)-10rem)))] min-w-0 flex-col gap-3"
            >
                <SearchInput
                    initialFocus
                    onKeyDown={move}
                    label="Find a page or resource"
                    maxLength={120}
                    placeholder="Pages, hosts, tasks, logs…"
                    value={input}
                    onChange={(next) => {
                        setInput(next);
                        area.current
                            ?.querySelector("[data-directory]")
                            ?.scrollTo({ top: 0 });
                    }}
                />
                <div
                    className={
                        "flex min-h-6 min-w-0 items-center gap-3 " +
                        (empty ? "flex-1 justify-center" : "justify-between")
                    }
                >
                    <output
                        className={
                            "flex min-w-0 items-center gap-2 text-sm font-medium " +
                            (unavailable ? "text-amber-300" : "text-primary-300") +
                            (empty ? " flex-col gap-3" : "")
                        }
                    >
                        <Status
                            aria-hidden="true"
                            size={empty ? 26 : 15}
                            className={
                                loading && !unavailable
                                    ? "shrink-0 motion-safe:animate-spin"
                                    : "shrink-0"
                            }
                        />
                        {summary}
                    </output>
                    {canOpen && (
                        <span
                            aria-hidden="true"
                            className="hidden shrink-0 items-center gap-2 text-xs text-primary-400 sm:flex"
                        >
                            <kbd className="inline-flex items-center gap-1 rounded border border-primary-700 bg-surface-card px-1.5 py-0.5 font-sans text-primary-200">
                                Enter <CornerDownLeft size={12} />
                            </kbd>
                            Open
                        </span>
                    )}
                </div>
                <div
                    data-directory
                    className={
                        empty
                            ? "shrink-0 rounded-xl border border-primary-700 bg-surface-card"
                            : "-mx-1 min-h-0 flex-1 overflow-y-auto overscroll-contain"
                    }
                >
                    {results.map(({ key, title, detail, icon: Icon, open }) => (
                        <button
                            type="button"
                            key={key}
                            data-result
                            onKeyDown={move}
                            className="group flex min-h-11 w-full min-w-0 items-center gap-3 rounded-xl px-3 py-2 text-left text-sm -outline-offset-2 hover:bg-white/8 focus-visible:bg-accent-400/10 focus-visible:outline-2 focus-visible:outline-accent-300"
                            onClick={() => {
                                close();
                                open();
                            }}
                        >
                            <Icon
                                className="size-4 shrink-0 text-accent-300"
                                aria-hidden="true"
                            />
                            <span className="min-w-0 flex-1">
                                <span
                                    className="block truncate font-medium text-primary-50"
                                    title={title}
                                >
                                    {title}
                                </span>
                                {!pages && (
                                    <span className="block truncate text-xs text-primary-400">
                                        {detail}
                                    </span>
                                )}
                            </span>
                            <ArrowRight
                                className="size-4 shrink-0 text-primary-500 transition-transform group-hover:translate-x-0.5 group-hover:text-primary-200 motion-reduce:transition-none"
                                aria-hidden="true"
                            />
                        </button>
                    ))}
                </div>
            </div>
        </Modal>
    );
}
