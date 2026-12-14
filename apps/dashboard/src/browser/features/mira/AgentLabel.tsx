import type { ReactNode } from "react";

import type { PicturedAgent } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";

/**
 * Name an agent, or Mira, in a picker, with its picture centred on the text.
 * @returns The small picture beside the name.
 */
export function AgentLabel({
    agent,
    children,
}: {
    /** The agent, or `mira` for Mira. */
    readonly agent: PicturedAgent | "mira";
    readonly children: ReactNode;
}) {
    return (
        <span className="inline-flex max-w-full items-center gap-1.5 align-top">
            <AgentPicture agent={agent} size="xs" />
            <span className="min-w-0 wrap-anywhere whitespace-normal">{children}</span>
        </span>
    );
}
