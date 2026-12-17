import { Modal, SearchInput } from "@homelab/ui";
import { ArrowRight, Search } from "lucide-react";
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
    const count = results.length - 1;
    let status = count + " matches";
    if (count === 1) status = "1 match";
    if (!count) status = "No matches";
    if (!input.trim()) status = "Go to";
    if (loading) status = "Searching…";
    if (failed.length > 0) status = "Unavailable · " + failed.join(", ");
    return (
        <Modal title="Search dashboard" icon={Search} onClose={close}>
            <div
                ref={area}
                className="flex h-[min(30rem,max(8rem,calc(var(--visual-height,100dvh)-10rem)))] min-w-0 flex-col gap-3"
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
                <div className="flex min-w-0 items-center justify-between gap-2 text-xs text-primary-400">
                    <output className={failed.length > 0 ? "text-amber-300" : undefined}>
                        {status}
                    </output>
                    <span aria-hidden="true" className="hidden shrink-0 sm:inline">
                        ↑ ↓ Move · Enter Open
                    </span>
                </div>
                <div
                    data-directory
                    className="-mx-1 min-h-0 flex-1 overflow-y-auto overscroll-contain"
                >
                    {results.map(({ key, title, detail, icon: Icon, open }) => (
                        <button
                            type="button"
                            key={key}
                            data-result
                            onKeyDown={move}
                            className="group flex w-full min-w-0 items-center gap-3 rounded-xl px-3 py-2 text-left text-sm -outline-offset-2 hover:bg-primary-800/65 focus-visible:bg-accent-400/10 focus-visible:outline-2 focus-visible:outline-accent-300"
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
                                <span className="block truncate text-xs text-primary-400">
                                    {detail}
                                </span>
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
