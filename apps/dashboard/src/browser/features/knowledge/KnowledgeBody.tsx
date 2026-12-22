import {
    Button,
    Markdown,
    MarkdownComponentsContext,
    SectionHeader,
    Select,
} from "@homelab/ui";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import {
    ArrowLeft,
    ArrowRight,
    BookMarked,
    FileText,
    GitFork,
    Link2,
} from "lucide-react";
import { type RefObject, useContext, useLayoutEffect, useRef } from "react";
import * as v from "valibot";

import { dayLabel, targets } from "./document";
import { KnowledgeIcon } from "./KnowledgeIcon";
import { KnowledgeLink } from "./KnowledgeLink";
import { type Library, type Page, symbol } from "./library";
import { knowledgeLocation } from "./location";
import { Manuals, released } from "./manuals";
import { outline } from "./outline";

/** Render one page at a time, keeping its supporting evidence and backlinks within reach.
 * @param props - Current content and active references.
 * @returns Sanitized Markdown, citations and links.
 */
export function KnowledgeBody({
    page,
    index,
    viewport,
}: {
    readonly viewport: RefObject<HTMLElement | null>;
    readonly page: Page;
    readonly index: Library;
}) {
    const navigate = useNavigate({ from: "/knowledge" });
    const location = v.parse(knowledgeLocation, useSearch({ from: "/knowledge" }));
    const article = useRef<HTMLDivElement>(null);
    const { parts, starts, sections, definitions } = outline(page.content, page.title);
    const line = location.atVersion === page.version ? location.line : undefined;
    const heading = sections.find((item) => item.value === location.section);
    const part =
        heading?.part ??
        (line
            ? Math.max(
                  0,
                  starts.findLastIndex((start) => start <= line)
              )
            : 0);
    const position = heading?.position;
    const local = line ?? 0;
    const prior = sections.findLast(
        (item) => item.part === part && item.line <= (line ?? 0)
    )?.position;
    const active = position ?? prior;
    function go(section?: string, at?: number) {
        void navigate({
            to: "/knowledge",
            search: {
                page: page.id,
                ...(page.archived && { archived: true as const }),
                ...(section && { section }),
                ...(at && { line: at, atVersion: page.version }),
            },
            hash: true,
            resetScroll: false,
            hashScrollIntoView: false,
        });
    }
    useLayoutEffect(() => {
        // Cached pages can mount in the same commit as their parent inspector.
        // Read both refs after it has attached the scrolling element.
        const frame = requestAnimationFrame(() => {
            const root = viewport.current;
            const area = article.current;
            if (!root || !area) return;
            const hit = local
                ? area.querySelector<HTMLElement>("[data-source-line]")
                : null;
            const target =
                hit ??
                (active === undefined
                    ? undefined
                    : area.querySelectorAll<HTMLElement>("h1,h2,h3,h4,h5,h6")[active]) ??
                (part ? area : undefined);
            if (!target) {
                root.scrollTop = 0;
                return;
            }
            if (hit?.tagName === "DIV") {
                const code = hit.querySelector("pre");
                if (code) {
                    const height = Number(
                        getComputedStyle(code).lineHeight.replace("px", "")
                    );
                    hit.scrollTop =
                        Math.max(0, Number(hit.dataset.sourceLine) - 4) * height;
                }
            }
            target.tabIndex = -1;
            target.focus({ preventScroll: true });
            const block = target.closest(".markdown-code-block") ?? target;
            root.scrollTop +=
                block.getBoundingClientRect().top -
                root.getBoundingClientRect().top -
                (hit ? 4 : 16);
        });
        return () => cancelAnimationFrame(frame);
    }, [viewport, part, active, local]);
    const sources = page.metadata?.sources ?? [];
    const origin = page.origin?.startsWith("docs/") ? page.origin : undefined;
    const manuals = new Map(
        [...index.byId.values()].flatMap((e) =>
            e.origin?.startsWith("docs/") ? [[e.origin, e.id] as const] : []
        )
    );
    const renderers = useContext(MarkdownComponentsContext);
    manuals.set("", page.id);
    const choices = sections.slice(0, 250);
    return (
        <div className="min-w-0 space-y-5">
            {choices.length > 1 && (
                <Select
                    label="Jump to section"
                    icon={FileText}
                    value={heading?.value ?? ""}
                    onChange={(value) => go(value)}
                    options={[
                        { value: "", label: "On this page" },
                        ...choices.map(({ label, value }) => ({ value, label })),
                    ]}
                />
            )}
            <div
                ref={article}
                className="min-w-0 [&_:is(th,td)]:min-w-24 [&_[data-source-line]]:bg-accent-400/8 [&_[data-source-line]]:focus-visible:outline-2 [&_[data-source-line]]:focus-visible:-outline-offset-2"
            >
                <Manuals value={manuals}>
                    <MarkdownComponentsContext value={{ ...renderers, a: KnowledgeLink }}>
                        <Markdown externalImages="ask" sourceLine={local}>
                            {{
                                type: "root",
                                children: [...definitions, ...parts[part]!.children],
                            }}
                        </Markdown>
                    </MarkdownComponentsContext>
                </Manuals>
            </div>
            {parts.length > 1 && (
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <Button
                        variant="secondary"
                        size="sm"
                        icon={ArrowLeft}
                        disabled={part === 0}
                        onClick={() => go(undefined, starts[part - 1])}
                    >
                        Previous
                    </Button>
                    <span className="text-xs text-primary-400">
                        {part + 1} / {parts.length}
                    </span>
                    <Button
                        variant="secondary"
                        size="sm"
                        icon={ArrowRight}
                        disabled={part === parts.length - 1}
                        onClick={() => go(undefined, starts[part + 1])}
                    >
                        Next
                    </Button>
                </div>
            )}
            {(origin || sources.length > 0) && (
                <section className="space-y-3">
                    <SectionHeader title="Sources" icon={BookMarked} />
                    <ul className="divide-y divide-primary-700 overflow-clip rounded-xl border border-primary-700 bg-surface-card text-sm leading-relaxed wrap-anywhere">
                        {origin && (
                            <li className="px-4 py-3">
                                <a
                                    href={released + origin}
                                    className="text-accent-300 hover:text-link-hover"
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    {origin}
                                </a>
                            </li>
                        )}
                        {sources.map((source, i) => (
                            <li key={i} className="space-y-1 px-4 py-3">
                                <div className="flex flex-wrap items-baseline gap-x-2">
                                    {source.url ? (
                                        <a
                                            target="_blank"
                                            rel="noreferrer"
                                            href={source.url}
                                            className="font-medium text-accent-300 hover:text-link-hover"
                                        >
                                            {source.label}
                                        </a>
                                    ) : (
                                        <span className="font-medium text-white">
                                            {source.label}
                                        </span>
                                    )}
                                    {source.date && (
                                        <time
                                            className="text-xs text-primary-400"
                                            dateTime={source.date}
                                        >
                                            {dayLabel(source.date)}
                                        </time>
                                    )}
                                </div>
                                {source.claim && (
                                    <p className="text-primary-300">{source.claim}</p>
                                )}
                            </li>
                        ))}
                    </ul>
                </section>
            )}
            {[
                { name: "Related pages", icon: Link2, rows: targets(page, index) },
                { name: "Backlinks", icon: GitFork, rows: index.from.get(page.id) ?? [] },
            ].map(
                ({ name, icon, rows }) =>
                    rows.length > 0 && (
                        <section key={name} className="space-y-3">
                            <SectionHeader title={name} icon={icon} />
                            <ul className="divide-y divide-primary-700 overflow-clip rounded-xl border border-primary-700 bg-surface-card">
                                {rows.map((item) => {
                                    return (
                                        <li key={item.id}>
                                            <Link
                                                to="/knowledge"
                                                hash={true}
                                                search={{ page: item.id }}
                                                resetScroll={false}
                                                hashScrollIntoView={false}
                                                className="flex items-start gap-2 px-4 py-3 text-sm font-medium wrap-anywhere text-primary-100 transition-colors hover:bg-white/5 hover:text-accent-300 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                                            >
                                                <KnowledgeIcon
                                                    icon={symbol(item)}

                                                    size={16}
                                                    className="mt-0.5 shrink-0"
                                                />
                                                {item.title}
                                            </Link>
                                        </li>
                                    );
                                })}
                            </ul>
                        </section>
                    )
            )}
        </div>
    );
}
