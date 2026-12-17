import type { HttpContracts } from "@homelab/contracts/generated/http";
import type { MiraBrowserTabs } from "@homelab/contracts/miraBrowser";
type ChromeCommand = Extract<
    HttpContracts["desktopChrome"]["input"],
    { command: unknown }
>["command"];
import { ghostButtonHover, IconButton } from "@homelab/ui";
import { ArrowLeft, ArrowRight, Globe2, Plus, RotateCw, X } from "lucide-react";
import { type ReactNode, type RefObject, useRef } from "react";

import { BrowserAddressField } from "./BrowserAddressField";

/** Show the host's actual tab list, history controls and address inside the chat workspace.
 * @returns Browser chrome scoped to the selected tab and the current control grant.
 */
export function BrowserNavigation({
    tabs,
    control,
    busy,
    pendingAction,
    closingTab,
    onCommand,
    windowControls,
    hostLabel,
    menu,
    field,
    onTabShown,
}: {
    readonly onTabShown?: (id: string) => void;
    readonly windowControls: ReactNode;
    readonly hostLabel?: ReactNode;
    readonly menu: ReactNode;
    readonly field: RefObject<HTMLInputElement | null>;
    readonly tabs: MiraBrowserTabs;
    readonly control: boolean;
    readonly busy: boolean;
    readonly pendingAction?: string | undefined;
    readonly closingTab?: string | undefined;
    readonly onCommand: (
        input: Extract<
            ChromeCommand,
            {
                action:
                    | "open"
                    | "select"
                    | "close"
                    | "back"
                    | "forward"
                    | "reload"
                    | "navigate";
            }
        >
    ) => void;
}) {
    const active = tabs.items.find((item) => item.id === tabs.selectedId);
    const disabled = !control || busy;
    const shown = useRef("");
    const showSelected = (strip: HTMLDivElement | null) => {
        if (!strip || shown.current === tabs.selectedId) return;
        const button = strip.querySelector<HTMLButtonElement>('[aria-selected="true"]');
        if (!button) return;
        shown.current = tabs.selectedId;
        const viewport = strip.getBoundingClientRect();
        const item = (button.parentElement ?? button).getBoundingClientRect();
        if (item.left < viewport.left) strip.scrollLeft += item.left - viewport.left;
        else if (item.right > viewport.right)
            strip.scrollLeft += item.right - viewport.right;
        if (document.activeElement === strip) button.focus({ preventScroll: true });
        onTabShown?.(tabs.selectedId);
    };
    if (!active) return null;
    return (
        <div className="@container/navigation shrink-0 border-b border-primary-700 bg-primary-950">
            <div className="flex min-w-0 items-center gap-0.5 px-1.5 pt-1 @max-[34rem]/navigation:flex-wrap">
                <div className="flex min-w-0 items-center gap-0.5 @max-[34rem]/navigation:w-full">
                    <div
                        ref={showSelected}
                        role="tablist"
                        tabIndex={-1}
                        aria-label="Browser tabs"
                        className="flex min-w-0 items-stretch gap-px overflow-x-auto overscroll-x-contain"
                    >
                        {tabs.items.map((tab, index) => {
                            const selected = tab.id === active.id;
                            const closing = closingTab === tab.id;
                            const closable = control && tabs.items.length > 1;
                            function close(target: HTMLElement) {
                                if (disabled || !closable) return;
                                const list =
                                    target.closest<HTMLElement>('[role="tablist"]');
                                // Wait for the host to choose the successor without stealing focus
                                // if the operator moves elsewhere before the reply arrives.
                                if (selected) list?.focus({ preventScroll: true });
                                else
                                    list?.querySelector<HTMLButtonElement>(
                                        '[aria-selected="true"]'
                                    )?.focus({ preventScroll: true });
                                onCommand({ action: "close", tabId: tab.id });
                            }
                            const title =
                                tab.title ||
                                (tab.url && URL.canParse(tab.url)
                                    ? new URL(tab.url).hostname
                                    : "New tab");
                            return (
                                <div
                                    key={tab.id}
                                    role="presentation"
                                    className={`group/tab flex w-48 items-center rounded-t-lg border border-b-0 ${selected ? "min-w-20 border-primary-700 bg-surface-panel text-primary-50" : `min-w-6 border-transparent text-primary-300 transition-colors motion-reduce:transition-none ${ghostButtonHover}`}`}
                                >
                                    <button
                                        type="button"
                                        role="tab"
                                        aria-selected={selected}
                                        aria-label={title}
                                        title={title}
                                        aria-disabled={disabled}
                                        tabIndex={selected ? 0 : -1}
                                        className="@container/tab flex h-10 min-w-0 flex-1 items-center justify-center rounded-t-lg text-xs font-medium focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-[disabled=false]:cursor-pointer"
                                        onClick={() => {
                                            if (!disabled && !selected)
                                                onCommand({
                                                    action: "select",
                                                    tabId: tab.id,
                                                });
                                        }}
                                        onKeyDown={(event) => {
                                            if (event.key === "Delete" && closable) {
                                                event.preventDefault();
                                                if (!event.repeat)
                                                    close(event.currentTarget);
                                                return;
                                            }
                                            const items = [
                                                ...(event.currentTarget
                                                    .closest('[role="tablist"]')
                                                    ?.querySelectorAll<HTMLButtonElement>(
                                                        '[role="tab"]'
                                                    ) ?? []),
                                            ];
                                            const i = items.indexOf(event.currentTarget);
                                            let next: number;
                                            if (event.key === "ArrowLeft")
                                                next =
                                                    (i + items.length - 1) % items.length;
                                            else if (event.key === "ArrowRight")
                                                next = (i + 1) % items.length;
                                            else if (event.key === "Home") next = 0;
                                            else if (event.key === "End")
                                                next = items.length - 1;
                                            else return;
                                            event.preventDefault();
                                            items[next]?.focus();
                                        }}
                                    >
                                        <Globe2
                                            size={14}
                                            aria-hidden="true"
                                            className="ml-2 hidden shrink-0 @min-[6rem]/tab:block"
                                        />
                                        <span className="mx-1 hidden flex-1 truncate text-left @min-[2.5rem]/tab:block @min-[6rem]/tab:mx-2">
                                            {title}
                                        </span>
                                        <span
                                            aria-hidden="true"
                                            className="tabular-nums @min-[2.5rem]/tab:hidden"
                                        >
                                            {index + 1}
                                        </span>
                                    </button>
                                    {closable && (
                                        <IconButton
                                            size="sm"
                                            icon={X}
                                            label={`Close tab: ${title}`}
                                            busy={closing}
                                            disabled={busy}
                                            className={`text-primary-400 hover:bg-transparent hover:text-primary-50 active:bg-transparent [&_svg]:size-3.5 ${selected ? "mr-0.5 size-8 min-h-8" : `h-7 min-h-7 w-[44%] max-w-7 ${closing ? "" : "hidden group-focus-within/tab:inline-flex group-hover/tab:inline-flex"}`}`}
                                            onClick={(event) =>
                                                close(event.currentTarget)
                                            }
                                        />
                                    )}
                                </div>
                            );
                        })}
                    </div>
                    <IconButton
                        icon={Plus}
                        label="New browser tab"
                        busy={pendingAction === "open"}
                        size="sm"
                        disabled={disabled || tabs.items.length >= 8}
                        className={`size-9 min-h-9 [&_svg]:size-4 ${tabs.items.length >= 8 ? "@max-[23rem]/navigation:hidden" : ""}`}
                        onClick={() => {
                            onCommand({ action: "open" });
                        }}
                    />
                </div>
                {windowControls && (
                    <div className="ml-auto flex max-w-full shrink-0 flex-wrap items-center justify-end gap-1 @max-[34rem]/navigation:w-full @max-[34rem]/navigation:py-1">
                        {hostLabel && <div className="mr-auto">{hostLabel}</div>}
                        {windowControls}
                    </div>
                )}
            </div>
            <div className="flex min-w-0 items-center gap-0.5 border-t border-primary-700 bg-surface-panel p-1.5 @max-[29rem]/navigation:[&>button]:size-7 @max-[29rem]/navigation:[&>button]:min-h-8 @max-[29rem]/navigation:[&>button_svg]:size-4">
                <IconButton
                    icon={ArrowLeft}
                    label="Go back"
                    busy={pendingAction === "back"}
                    size="sm"
                    className="size-9 min-h-9 [&_svg]:size-4"
                    disabled={disabled || !tabs.canGoBack}
                    onClick={() => onCommand({ action: "back", tabId: active.id })}
                />
                <IconButton
                    icon={ArrowRight}
                    label="Go forward"
                    busy={pendingAction === "forward"}
                    size="sm"
                    className="size-9 min-h-9 [&_svg]:size-4"
                    disabled={disabled || !tabs.canGoForward}
                    onClick={() => onCommand({ action: "forward", tabId: active.id })}
                />
                <IconButton
                    icon={RotateCw}
                    label="Reload page"
                    busy={pendingAction === "reload"}
                    size="sm"
                    className="size-9 min-h-9 [&_svg]:size-4"
                    disabled={disabled || !active.url}
                    onClick={() => onCommand({ action: "reload", tabId: active.id })}
                />
                <BrowserAddressField
                    key={active.id}
                    field={field}
                    url={active.url}
                    readOnly={!control}
                    blocked={busy}
                    onNavigate={(url) =>
                        onCommand({ action: "navigate", tabId: active.id, url })
                    }
                />
                {menu}
            </div>
            {tabs.warning && (
                <output className="block border-t border-primary-700 px-3 py-2 text-xs text-amber-300">
                    {tabs.warning}
                </output>
            )}
        </div>
    );
}
