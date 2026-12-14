import type { MiraAgent, MiraFileCounts } from "@homelab/contracts/mira";
import { SearchInput, Select } from "@homelab/ui";
import {
    FileCode,
    Files,
    History,
    ListTodo,
    type LucideIcon,
    MessageSquareOff,
    Paperclip,
    Timer,
    Upload,
} from "lucide-react";
import type { ReactNode } from "react";

import type { PicturedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { type FileScope, fileSources, scopeCount, scopeTitle } from "./libraryFile";

interface Entry {
    readonly scope: FileScope;
    readonly label: string;
    /** The source's icon, unless an agent's picture stands for it. */
    readonly icon?: LucideIcon;
    /** The agent, or Mira, whose picture stands for the source. */
    readonly agent?: PicturedAgent | "mira";
}

/**
 * Choose the part of the library to show and search it by name. Wide layouts list every
 * source with its count; narrow ones offer the same choice as a single select, beside the
 * type select the library passes in for phones.
 * @returns The library's search field and source navigation.
 */
export function FileLibraryRail({
    scope,
    onScope,
    search,
    onSearch,
    counts,
    profiles,
    children,
}: {
    readonly scope: FileScope;
    readonly onScope: (scope: FileScope) => void;
    readonly search: string;
    readonly onSearch: (search: string) => void;
    /** The first page's counts; the entries show no count before they load. */
    readonly counts: MiraFileCounts | undefined;
    readonly profiles: readonly MiraAgent[] | undefined;
    /** The type select, shown beside the source select where the type bar has no room. */
    readonly children: ReactNode;
}) {
    const listed = counts?.sources.agents ?? [];
    // Keep the chosen agent listed when a search leaves it no files.
    const chosen =
        scope.startsWith("agent:") &&
        !listed.some((agent) => `agent:${agent.id}` === scope)
            ? [{ id: scope.slice(6), name: scopeTitle(scope, counts, profiles) }]
            : [];
    const agents = [...listed, ...chosen].map((agent) => ({
        scope: `agent:${agent.id}` as const,
        label: agent.name,
        agent: profiles?.find((entry) => entry.id === agent.id) ?? { id: agent.id },
    }));
    const groups: readonly {
        readonly heading?: string;
        readonly entries: readonly Entry[];
    }[] = [
        {
            entries: [
                { scope: "all", label: fileSources.all, icon: Files },
                { scope: "recent", label: fileSources.recent, icon: History },
                { scope: "shared", label: fileSources.shared, icon: Paperclip },
                { scope: "work", label: fileSources.work, icon: FileCode },
            ],
        },
        {
            heading: "Sources",
            entries: [
                { scope: "uploads", label: fileSources.uploads, icon: Upload },
                { scope: "mira", label: fileSources.mira, agent: "mira" },
                ...agents,
                { scope: "automations", label: fileSources.automations, icon: Timer },
                { scope: "tasks", label: fileSources.tasks, icon: ListTodo },
                {
                    scope: "notInChat",
                    label: fileSources.notInChat,
                    icon: MessageSquareOff,
                },
            ],
        },
    ];
    const entries = groups.flatMap((group) => group.entries);
    return (
        <div className="min-w-0 space-y-3">
            <SearchInput
                label="Search library"
                placeholder="Search library"
                value={search}
                onChange={onSearch}
                maxLength={160}
            />
            <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,9.75rem),1fr))] gap-2 @4xl/library:hidden">
                <Select
                    label="Show files from"
                    className="h-auto [&>span]:wrap-anywhere [&>span]:whitespace-normal"
                    value={scope}
                    onChange={onScope}
                    options={entries.map((entry) => {
                        const count = scopeCount(entry.scope, counts);
                        return {
                            value: entry.scope,
                            label:
                                count === undefined
                                    ? entry.label
                                    : `${entry.label} · ${count}`,
                        };
                    })}
                />
                {children}
            </div>
            <nav aria-label="Library sources" className="hidden @4xl/library:block">
                {groups.map((group) => (
                    <div key={group.heading ?? "library"}>
                        {group.heading && (
                            <h3 className="px-2.5 pt-4 pb-1 text-xs font-semibold tracking-wide text-primary-400 uppercase">
                                {group.heading}
                            </h3>
                        )}
                        <ul className="space-y-0.5">
                            {group.entries.map((entry) => {
                                const active = entry.scope === scope;
                                const count = scopeCount(entry.scope, counts);
                                const Icon = entry.icon;
                                return (
                                    <li key={entry.scope}>
                                        <button
                                            type="button"
                                            aria-current={active ? "true" : undefined}
                                            onClick={() => onScope(entry.scope)}
                                            className={`flex min-h-9 w-full cursor-pointer items-center gap-2.5 rounded-lg px-2.5 text-left text-sm transition-colors outline-none focus-visible:ring-2 focus-visible:ring-accent-300 motion-reduce:transition-none ${active ? "bg-accent-900 font-medium text-accent-100 ring-1 ring-accent-400/40 ring-inset" : "text-primary-300 hover:bg-primary-800 hover:text-primary-50"}`}
                                        >
                                            {Icon ? (
                                                <Icon
                                                    size={16}
                                                    aria-hidden="true"
                                                    className="shrink-0 text-primary-400"
                                                />
                                            ) : (
                                                entry.agent && (
                                                    <AgentPicture agent={entry.agent} />
                                                )
                                            )}
                                            <span className="min-w-0 flex-1 truncate">
                                                {entry.label}
                                            </span>
                                            {count !== undefined && (
                                                <span className="text-xs text-primary-400 tabular-nums">
                                                    {count}
                                                </span>
                                            )}
                                        </button>
                                    </li>
                                );
                            })}
                        </ul>
                    </div>
                ))}
            </nav>
        </div>
    );
}
