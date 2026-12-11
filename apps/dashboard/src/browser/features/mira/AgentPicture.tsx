import type { LucideIcon } from "lucide-react";

import {
    AGENT_COLORS,
    AGENT_ICONS,
    agentPicture,
    MIRA,
    OPERATOR,
    type PicturedAgent,
} from "./agentAppearance";

const sizes = {
    xs: { box: "size-4 rounded", icon: 11 },
    sm: { box: "size-5 rounded-md", icon: 13 },
    md: { box: "size-7 rounded-lg", icon: 17 },
    lg: { box: "size-12 rounded-xl", icon: 28 },
} as const;

/**
 * An agent's picture, Mira's or the operator's: a coloured rounded tile with a white
 * icon. It accompanies the name, so it is hidden from assistive technology.
 * @returns The tile in the agent's chosen or automatic colour and icon, or Mira's or the
 * operator's own.
 */
export function AgentPicture({
    agent,
    size = "sm",
    className,
}: {
    /** The agent, `mira` for Mira, or `operator` for the operator. */
    readonly agent: PicturedAgent | "mira" | "operator";
    readonly size?: keyof typeof sizes;
    readonly className?: string;
}) {
    let color: string = MIRA.className;
    let Icon: LucideIcon = MIRA.icon;
    if (agent === "operator") {
        color = OPERATOR.className;
        Icon = OPERATOR.icon;
    } else if (agent !== "mira") {
        const picture = agentPicture(agent);
        color = AGENT_COLORS[picture.color].className;
        Icon = AGENT_ICONS[picture.icon].icon;
    }
    return (
        <span
            aria-hidden="true"
            className={`inline-grid shrink-0 place-items-center text-white ${sizes[size].box} ${color} ${className ?? ""}`}
        >
            <Icon size={sizes[size].icon} strokeWidth={2.25} />
        </span>
    );
}
