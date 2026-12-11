import type { MiraAgent, MiraChannel } from "@homelab/contracts/mira";
import { Hash } from "lucide-react";

import { MIRA } from "./agentAppearance";
import { AgentFaces } from "./AgentFaces";
import { AgentPicture } from "./AgentPicture";

/**
 * Name who answers a conversation, as its header shows it: a thread's channel, then the
 * agent, the thread's leader or Mira, then the thread's other members.
 * @returns The channel, when there is one, and the speakers with their pictures.
 */
export function ChatSpeakers({
    agent,
    channel,
    agents,
}: {
    /** The agent who answers, if any; Mira otherwise. */
    readonly agent: MiraAgent | undefined;
    readonly channel: MiraChannel | undefined;
    readonly agents: readonly MiraAgent[] | undefined;
}) {
    const others = (channel?.members ?? []).flatMap((member) =>
        member === agent?.id ? [] : (agents?.find((entry) => entry.id === member) ?? [])
    );
    const speakers = [
        agent?.name ?? MIRA.name,
        ...others.map((entry) => entry.name),
    ].join(", ");
    return (
        <>
            {channel && (
                <span className="inline-flex max-w-full min-w-0 items-center gap-1 px-1.5 text-xs font-semibold text-primary-100">
                    <Hash
                        aria-hidden="true"
                        size={14}
                        className="shrink-0 text-primary-300"
                    />
                    <span className="sr-only">Channel</span>
                    <span className="truncate">{channel.name}</span>
                </span>
            )}
            <span className="inline-flex max-w-full min-w-0 items-center gap-1.5 px-1.5 text-xs font-semibold text-primary-100">
                {others.length > 0 ? (
                    <AgentFaces
                        agents={[agent ?? "mira", ...others]}
                        ring="ring-surface-panel"
                    />
                ) : (
                    <AgentPicture agent={agent ?? "mira"} size="xs" />
                )}
                <span className="sr-only">{others.length > 0 ? "Agents" : "Agent"}</span>
                <span title={speakers} className="truncate">
                    {speakers}
                </span>
            </span>
        </>
    );
}
