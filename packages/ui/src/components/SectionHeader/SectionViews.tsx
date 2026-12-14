import { Activity, type ReactNode, useSyncExternalStore } from "react";

import { Select } from "../Select/Select";
import { SectionContent } from "./SectionContent";

function subscribe(notify: () => void) {
    globalThis.addEventListener("hashchange", notify);
    globalThis.addEventListener("popstate", notify);
    return () => {
        globalThis.removeEventListener("hashchange", notify);
        globalThis.removeEventListener("popstate", notify);
    };
}

function readSection() {
    return globalThis.location.hash.slice(1);
}

/** Keep one panel visible and preserve local edits and filters across section links.
 * @returns Native links with browser history and the selected section's content.
 */
export function SectionViews({
    label,
    defaultSection,
    notice,
    sections,
}: {
    readonly label: string;
    readonly defaultSection?: string;
    readonly notice?: ReactNode;
    readonly sections: readonly {
        readonly id: string;
        readonly label: string;
        /** A single result list that should fit below the section selector. */
        readonly list?: boolean;
        readonly content: ReactNode;
    }[];
}) {
    const fragment = useSyncExternalStore(subscribe, readSection);
    const current =
        sections.find((section) => section.id === (fragment || defaultSection)) ??
        sections[0];
    return (
        <div
            data-ui="section-views"
            data-list={current?.list || undefined}
            className="@container/section-views flex min-h-0 min-w-0 flex-1 flex-col gap-4"
        >
            {current && sections.length > 1 && (
                <nav
                    aria-label={label}
                    id={current.id}
                    className="min-w-0 shrink-0 @min-[48rem]/section-views:border-b @min-[48rem]/section-views:border-primary-700 @min-[48rem]/section-views:pb-2"
                >
                    <div className="@min-[48rem]/section-views:hidden">
                        <Select
                            label={`${label}, ${current.label}`}
                            value={current.id}
                            options={sections.map(({ id, label: name }) => ({
                                value: id,
                                label: name,
                            }))}
                            onChange={(id) => {
                                globalThis.location.hash = id;
                            }}
                        />
                    </div>
                    <div className="hidden gap-1 @min-[48rem]/section-views:flex">
                        {sections.map((section) => (
                            <a
                                key={section.id}
                                href={`#${section.id}`}
                                onClick={(event) => {
                                    // A fragment points at the shared nav. Keep the active
                                    // keyboard link focused when the browser scrolls to it.
                                    if (
                                        event.detail !== 0 ||
                                        event.metaKey ||
                                        event.ctrlKey ||
                                        event.altKey ||
                                        event.shiftKey
                                    )
                                        return;
                                    const link = event.currentTarget;
                                    requestAnimationFrame(() => {
                                        if (
                                            link.isConnected &&
                                            document.activeElement === document.body
                                        )
                                            link.focus({ preventScroll: true });
                                    });
                                }}
                                aria-current={
                                    section === current ? "location" : undefined
                                }
                                className="inline-flex min-h-11 items-center rounded-lg px-3 text-sm font-medium text-primary-300 hover:bg-primary-800 hover:text-primary-100 focus-visible:outline-2 focus-visible:outline-accent-300 aria-[current=location]:bg-accent-400/15 aria-[current=location]:text-accent-300"
                            >
                                {section.label}
                            </a>
                        ))}
                    </div>
                </nav>
            )}
            {sections.map((section) => (
                <Activity
                    key={section.id}
                    mode={section === current ? "visible" : "hidden"}
                >
                    {section.list ? (
                        <SectionContent label={section.label}>
                            {notice && (
                                <div className="mx-4 mt-3 space-y-3 empty:hidden sm:mx-5">
                                    {notice}
                                </div>
                            )}
                            {section.content}
                        </SectionContent>
                    ) : (
                        <div className="flex min-w-0 flex-col gap-4">
                            {notice}
                            {section.content}
                        </div>
                    )}
                </Activity>
            ))}
        </div>
    );
}
