import { type LucideIcon, UserRound } from "lucide-react";
import type { ReactNode } from "react";

import type { PicturedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";

/**
 * Show the assignee or author with a profile or a neutral source icon.
 * @returns The small picture beside the name.
 */
export function AgentLabel({
    agent,
    icon: Icon = UserRound,
    children,
}: {
    /** Use a neutral tile for system authors and missing specialists. */
    readonly icon?: LucideIcon;
    readonly agent?: PicturedAgent | "mira" | "operator" | undefined;
    readonly children: ReactNode;
}) {
    return (
        <span className="inline-flex max-w-full min-w-0 items-start gap-1.5 align-middle">
            {agent ? (
                <AgentPicture
                    agent={agent}
                    size="xs"
                    className="mt-[calc(0.5lh-0.5rem)]"
                />
            ) : (
                <span
                    aria-hidden="true"
                    className="mt-[calc(0.5lh-0.5rem)] inline-grid size-4 shrink-0 place-items-center rounded bg-primary-600 text-white"
                >
                    <Icon size={11} strokeWidth={2.25} />
                </span>
            )}
            <span className="min-w-0 wrap-anywhere whitespace-normal">{children}</span>
        </span>
    );
}
