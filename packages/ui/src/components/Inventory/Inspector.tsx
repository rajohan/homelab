import { ArrowLeft, Expand, type LucideIcon, Shrink, X } from "lucide-react";
import {
    type ReactNode,
    type Ref,
    useContext,
    useEffectEvent,
    useId,
    useLayoutEffect,
    useRef,
    useState,
} from "react";
import { createPortal } from "react-dom";

import {
    InspectorPage,
    InspectorParent,
    InspectorScope,
    InspectorTarget,
} from "../../lib/inspectorTarget";
import { ListSortTarget } from "../../lib/listSortTarget";
import { scrollViewport } from "../../lib/scrollViewport";
import { IconButton } from "../Button/IconButton";
import { BreakableName } from "./BreakableName";

// A selection can replace the portal in one React commit. Capture the new
// row before the old column is removed, while both still have their real size.
type Opener = HTMLElement | SVGAElement;
const switching = new WeakMap<Opener, () => void>();

function rememberPosition(trigger: Opener) {
    const viewport = trigger.closest<HTMLElement>(scrollViewport);
    // The virtualizer keeps rows in place inside its viewport. The viewport
    // itself can move down the page when neighboring cards stack.
    const anchor = viewport && trigger.closest("[data-index]") ? viewport : trigger;
    const top = () => anchor.getBoundingClientRect().top;
    const y = top();
    const inset = y - (viewport?.getBoundingClientRect().top ?? 0);
    return () => {
        if (!anchor.isConnected || anchor.getClientRects().length === 0) return;
        // A task can move with its entire lane and inside its lane.
        if (viewport && anchor !== viewport) {
            const rect = viewport.getBoundingClientRect();
            const target = y >= rect.top && y < rect.bottom ? y : rect.top + inset;
            viewport.scrollTop += top() - target;
        }
        // Stay at the top when a wider row simply reflows and the opener
        // is still fully visible. A displaced row further down stays in reach.
        if (
            globalThis.scrollY === 0 &&
            anchor.getBoundingClientRect().bottom <= globalThis.innerHeight
        )
            return;
        const delta = top() - y;
        if (Math.abs(delta) >= 0.5) {
            globalThis.scrollBy({ top: delta, behavior: "instant" });
        }
    };
}

// Keep the record aligned with the list until the document scrolls past its
// heading. Measure the actual toolbar, including wrapped controls and tabs.
function alignInspector(host: HTMLElement) {
    const page = host.previousElementSibling;
    const header = page?.querySelector('[data-ui="page-header"]');
    if (!header) return;
    const toolbar = header.nextElementSibling?.matches('[data-ui="filter-bar"]')
        ? header.nextElementSibling
        : (header.nextElementSibling?.querySelector(
              ':scope > [data-ui="section-links"]'
          ) ?? header);

    const align = () => {
        let content = toolbar.nextElementSibling;
        // Inactive sections retain their nodes and have no layout box.
        while (content && content.getClientRects().length === 0)
            content = content.nextElementSibling;
        const inset = content
            ? Math.max(
                  0,
                  content.getBoundingClientRect().top - host.getBoundingClientRect().top
              )
            : 0;
        host.style.setProperty("--inspector-inset", inset + "px");
    };
    const observer = new ResizeObserver(align);
    observer.observe(host, { box: "border-box" });
    observer.observe(header);
    if (toolbar !== header) observer.observe(toolbar);
    globalThis.addEventListener("scroll", align, { passive: true });
    align();
    return () => {
        observer.disconnect();
        globalThis.removeEventListener("scroll", align);
        host.style.removeProperty("--inspector-inset");
    };
}

/** Present details beside the caller, using the full available width in a compact layout.
 * @param props - Header, content and return action for one selected record.
 * @returns A named region with its own scrolling area, independent of the original list.
 */
export function Inspector({
    title,
    compactTitle = "Details",
    returnTo = "list",
    triggerId,
    editor = false,
    allowSelection = false,
    icon: Icon,
    titleAccessory,
    description,
    navigation,
    listSort = false,
    contentRef,
    footer,
    onClose,
    dismissible = true,
    children,
}: {
    readonly title: string;
    /** Short label when the full name moves into the body. Use null when the view
     * already exposes the full text, e.g. in the message envelope. */
    readonly compactTitle?: string | null;
    readonly returnTo?: string;
    /** The current row when one panel can show several records without remounting. */
    readonly triggerId?: string | undefined;
    /** Use the same panel for a form, keeping its source visible for reference. */
    readonly editor?: boolean;
    /** Let a clean form be replaced from its source list until the first edit. */
    readonly allowSelection?: boolean;
    readonly icon?: LucideIcon | undefined;
    readonly titleAccessory?: ReactNode;
    readonly description?: string | undefined;
    readonly navigation?: ReactNode;
    readonly listSort?: boolean;
    readonly contentRef?: Ref<HTMLElement>;
    readonly footer?: ReactNode;
    readonly onClose: () => void;
    readonly dismissible?: boolean;
    readonly children: ReactNode;
}) {
    const host = useContext(InspectorTarget);
    const parent = useContext(InspectorParent);
    const wrap = useContext(InspectorScope);
    const page = useContext(InspectorPage);
    const section = useRef<HTMLElement>(null);
    const heading = useRef<HTMLHeadingElement>(null);
    const close = useRef<HTMLButtonElement>(null);
    const label = useRef<HTMLSpanElement>(null);
    const accessory = useRef<HTMLDivElement>(null);
    const subtitle = useRef<HTMLSpanElement>(null);
    const [overflow, setOverflow] = useState<"title" | "description">();
    const titleInBody = compactTitle !== null && overflow === "title";
    const descriptionInBody = titleInBody || overflow === "description";
    const [sortTarget, setSortTarget] = useState<HTMLDivElement | null>(null);
    const [expanded, setExpanded] = useState(false);
    const id = useId();
    const hasAccessory = Boolean(titleAccessory);
    useLayoutEffect(() => {
        const node = label.current;
        const detail = subtitle.current;
        if (!node) return;
        const status = accessory.current;
        // Only the hidden full name uses the available row width. The visible
        // title keeps its natural width so the status always follows it.
        const measure = () => {
            if (status)
                node.style.setProperty(
                    "--status-width",
                    status.getBoundingClientRect().width + "px"
                );
            if (!node.clientWidth) return;
            if (compactTitle !== null && node.scrollHeight > node.clientHeight + 1)
                setOverflow("title");
            else if (detail && detail.scrollHeight > detail.clientHeight + 1)
                setOverflow("description");
            else setOverflow(undefined);
        };
        const observer = new ResizeObserver(measure);
        observer.observe(node);
        if (status) observer.observe(status);
        if (detail) observer.observe(detail);
        measure();
        return () => observer.disconnect();
    }, [title, description, host, compactTitle, hasAccessory]);
    // Editors sit beside their source list. A click in the list must
    // never replace an unsaved form or switch the target of an in-flight save.
    useLayoutEffect(() => {
        const node = section.current;
        const source = node?.parentElement?.previousElementSibling;
        if (!editor || allowSelection || !node || !host || !source) return;
        node.dataset.protectDraft = "";
        source.toggleAttribute("inert", true);
        return () => {
            delete node.dataset.protectDraft;
            source.toggleAttribute(
                "inert",
                !!host.querySelector(":scope > [data-protect-draft]")
            );
        };
    }, [editor, allowSelection, host]);
    const escape = useEffectEvent((event: KeyboardEvent) => {
        if (
            event.key !== "Escape" ||
            event.defaultPrevented ||
            !dismissible ||
            event.isComposing
        )
            return;
        if (
            !(event.target instanceof Element) ||
            event.target.closest("dialog,[popover],[contenteditable=true]") ||
            section.current?.querySelector(":popover-open") ||
            event.target.closest('[data-ui="inspector"]') !== section.current
        )
            return;
        event.preventDefault();
        onClose();
    });
    useLayoutEffect(() => {
        const node = section.current;
        if (!node) return;
        const row = () =>
            triggerId
                ? document.querySelector<HTMLElement>("#" + CSS.escape(triggerId))
                : null;
        const origin = row() ?? document.activeElement;
        const trigger =
            (origin instanceof HTMLElement || origin instanceof SVGAElement) &&
            origin !== document.body
                ? origin
                : null;
        const restorePosition =
            trigger && host && !parent
                ? (switching.get(trigger) ?? rememberPosition(trigger))
                : undefined;
        // Hidden Activity sections disconnect effects but retain their portal nodes.
        node.dataset.inspecting = "";
        trigger?.toggleAttribute("data-inspected", true);
        restorePosition?.();
        const onKeyDown = (event: KeyboardEvent) => {
            // In a side column the panel follows the entire list in DOM order.
            // Return to the opener on Shift+Tab when there is no visible Back button.
            if (
                event.key === "Tab" &&
                event.shiftKey &&
                !event.defaultPrevented &&
                event.target === heading.current &&
                node.querySelector(".inspector-back")?.getClientRects().length === 0
            ) {
                // A deep link can load before its row. A filtered or virtualized
                // list may have no visible opener at all.
                const target = row() ?? trigger;
                if (target?.getClientRects().length) target.focus();
                if (document.activeElement === heading.current) close.current?.focus();
                if (document.activeElement !== heading.current) event.preventDefault();
            }
            escape(event);
        };
        globalThis.addEventListener("keydown", onKeyDown);
        const initial =
            node.querySelector<HTMLElement>("[data-autofocus]") ?? heading.current;
        initial?.focus({ preventScroll: true });
        return () => {
            const restore =
                node.contains(document.activeElement) ||
                document.activeElement === document.body;
            const next = document.activeElement;
            if (
                !restore &&
                host &&
                (next instanceof HTMLElement || next instanceof SVGAElement) &&
                !host.contains(next)
            ) {
                switching.set(next, rememberPosition(next));
                queueMicrotask(() => switching.delete(next));
            }
            delete node.dataset.inspecting;
            trigger?.toggleAttribute("data-inspected", false);
            globalThis.removeEventListener("keydown", onKeyDown);
            // Restore before a replacement panel mounts so it can inherit the
            // original row even when a loading screen gives way to the result.
            if (restore) restorePosition?.();
            if (restore && trigger?.isConnected)
                trigger.focus({ preventScroll: !triggerId });
        };
    }, [host, parent, triggerId]);
    useLayoutEffect(() => {
        return host && !parent && !expanded ? alignInspector(host) : undefined;
    }, [host, parent, expanded]);
    useLayoutEffect(() => {
        const node = section.current;
        if (!node || !expanded) return;
        const top = globalThis.scrollY;
        node.dataset.expanded = "";
        return () => {
            delete node.dataset.expanded;
            if (top && node.dataset.inspecting !== undefined)
                globalThis.scrollTo({ top, behavior: "instant" });
        };
    }, [expanded]);
    if (host === null) return null;
    const expandLabel = editor ? "Expand editor" : "Expand details";
    const view = (
        <section
            ref={section}
            aria-labelledby={id}
            data-ui="inspector"
            data-editor={editor || undefined}
            className="group/inspector @container/inspector flex h-full min-h-0 min-w-0 flex-col overflow-hidden rounded-2xl border border-primary-700 bg-surface-panel text-primary-50"
        >
            <header className="@container/section-header relative flex inspector-header max-h-[42dvh] shrink-0 items-start gap-2 overflow-y-auto border-b border-primary-700 bg-surface-heading p-3 @max-[21rem]/inspector:gap-1 @max-[21rem]/inspector:px-2 @max-[18rem]/inspector:px-1.5">
                <IconButton
                    icon={ArrowLeft}
                    label={`Back to ${parent ?? returnTo}`}
                    size="sm"
                    onClick={onClose}
                    disabled={!dismissible}
                    className={parent ? "" : "inspector-back"}
                />
                <div className="flex min-w-0 flex-1 flex-wrap items-start gap-1 self-center @min-[26rem]/inspector:gap-x-2">
                    <div className="inspector-identity flex min-w-0 flex-1 gap-2 self-center @max-[26rem]/inspector:contents">
                        {Icon && (
                            <span className="grid h-lh shrink-0 place-items-center text-base leading-snug text-accent-300 @max-[26rem]/inspector:hidden">
                                <Icon size={19} aria-hidden="true" />
                            </span>
                        )}
                        <div className="min-w-0 flex-1 @max-[26rem]/inspector:contents">
                            <div className="relative flex min-w-0 flex-1 items-start gap-2 self-center overflow-clip">
                                <h2
                                    ref={heading}
                                    id={id}
                                    tabIndex={-1}
                                    aria-label={title}
                                    title={compactTitle === null ? title : undefined}
                                    className="min-w-0 text-base leading-snug font-semibold tracking-tight wrap-anywhere outline-none"
                                >
                                    <span
                                        ref={label}
                                        className={
                                            titleInBody
                                                ? "invisible absolute inset-x-0 top-0 line-clamp-2" +
                                                  (hasAccessory
                                                      ? " me-[calc(var(--status-width,0px)+--spacing(2))]"
                                                      : "")
                                                : "line-clamp-2"
                                        }
                                    >
                                        <BreakableName>{title}</BreakableName>
                                    </span>
                                    {titleInBody && compactTitle}
                                </h2>
                                {hasAccessory && (
                                    <div
                                        ref={accessory}
                                        className="flex max-w-1/2 shrink-0 flex-wrap items-start gap-1 has-[>:nth-child(2)]:max-w-4/5"
                                    >
                                        {titleAccessory}
                                    </div>
                                )}
                            </div>
                            {description && (
                                <p
                                    className={`text-sm wrap-anywhere text-primary-400 @max-[26rem]/inspector:order-last @max-[26rem]/inspector:w-full ${descriptionInBody ? "invisible h-0 overflow-hidden" : "@min-[26rem]/inspector:mt-1"}`}
                                >
                                    <span ref={subtitle} className="line-clamp-2">
                                        <BreakableName>{description}</BreakableName>
                                    </span>
                                </p>
                            )}
                        </div>
                    </div>
                    {listSort && (
                        <div
                            ref={setSortTarget}
                            className="shrink-0 empty:hidden @min-[30rem]/inspector:max-w-48 @min-[30rem]/inspector:[&>div]:@container-normal"
                        />
                    )}
                    {dismissible && page}
                    {navigation && (
                        <div className="inspector-navigation ms-auto flex min-w-0 shrink-0 items-center justify-end gap-1">
                            {navigation}
                        </div>
                    )}
                    <div className="inspector-controls flex shrink-0 items-center gap-1">
                        <IconButton
                            size="sm"
                            icon={expanded ? Shrink : Expand}
                            label={expanded ? `Show ${returnTo}` : expandLabel}
                            aria-pressed={expanded}
                            onClick={() => setExpanded(!expanded)}
                        />
                        {!parent && (
                            <IconButton
                                size="sm"
                                icon={X}
                                ref={close}
                                label={editor ? "Close editor" : "Close details"}
                                disabled={!dismissible}
                                onClick={onClose}
                            />
                        )}
                    </div>
                </div>
            </header>
            <section
                ref={contentRef}
                aria-label={`${title} content`}
                data-ui="overlay-body"
                tabIndex={0}
                className="relative scroll-anchor-boundary flex-auto overflow-y-auto overscroll-contain p-3 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 @min-[32rem]/inspector:p-5"
            >
                {descriptionInBody && (
                    <div className="mb-4 space-y-1 wrap-anywhere">
                        {titleInBody && (
                            <p className="text-base leading-snug font-semibold tracking-tight">
                                <BreakableName>{title}</BreakableName>
                            </p>
                        )}
                        {description && (
                            <p className="text-sm text-primary-400">
                                <BreakableName>{description}</BreakableName>
                            </p>
                        )}
                    </div>
                )}
                <InspectorParent value={title}>
                    <InspectorPage value={null}>
                        <ListSortTarget value={sortTarget}>
                            {wrap(children)}
                        </ListSortTarget>
                    </InspectorPage>
                </InspectorParent>
            </section>
            {footer && (
                <div className="shrink-0 border-t border-primary-700 bg-surface-heading p-3">
                    {footer}
                </div>
            )}
        </section>
    );
    return host ? createPortal(view, host) : view;
}
