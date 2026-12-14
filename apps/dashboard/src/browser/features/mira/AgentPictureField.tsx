import type { MiraAgentColor, MiraAgentIcon } from "@homelab/contracts/mira";
import { Button, Fieldset } from "@homelab/ui";
import { Dices, RotateCcw } from "lucide-react";
import { useId } from "react";

import {
    AGENT_COLORS,
    AGENT_ICONS,
    agentPicture,
    randomPicture,
} from "./agentAppearance";
import { PictureOption } from "./PictureOption";

/** An agent's picture choice: a colour and an icon, each `null` for the automatic one. */
export interface PictureChoice {
    readonly color: MiraAgentColor | null;
    readonly icon: MiraAgentIcon | null;
}

/** The tile of an automatic choice: an outline, as nothing is chosen. */
const automaticTile =
    "border border-dashed border-primary-500 text-[0.65rem] font-semibold text-primary-200";

/**
 * The colour and icon rows share their columns: the automatic tile and ten choices on one
 * line with a fine pointer and room for it, else two lines of larger tiles.
 */
const choiceGrid = "grid grid-cols-6 gap-1.5 sm:pointer-fine:grid-cols-11";

/**
 * Choose an agent's picture: a colour and an icon, each automatic unless chosen, with a
 * random pick and a way back to the automatic picture.
 * @returns The preview with the agent's name and title, and the colour and icon choices.
 */
export function AgentPictureField({
    agent,
    name,
    title,
    value,
    disabled = false,
    onChange,
}: {
    /** The saved agent the automatic picture is drawn from; a new agent has none yet. */
    readonly agent: string | undefined;
    /** The name and title as typed, which the preview shows beside the picture. */
    readonly name: string;
    readonly title: string;
    readonly value: PictureChoice;
    readonly disabled?: boolean;
    readonly onChange: (value: PictureChoice) => void;
}) {
    const automatic = agent ? agentPicture({ id: agent }) : undefined;
    const color = value.color ?? automatic?.color;
    const icon = value.icon ?? automatic?.icon ?? "bot";
    const Icon = AGENT_ICONS[icon].icon;
    const group = useId();
    return (
        <Fieldset legend="Picture" disabled={disabled}>
            {/* The preview starts where the tiles start and the actions end where they end. */}
            <div className="flex flex-wrap items-center gap-3">
                <span
                    aria-hidden="true"
                    className={`grid size-12 shrink-0 place-items-center rounded-xl text-white ${color ? AGENT_COLORS[color].className : "border border-dashed border-primary-500 bg-primary-800"}`}
                >
                    <Icon size={28} strokeWidth={2.25} />
                </span>
                <div aria-hidden="true" className="min-w-24 flex-1">
                    <p className="truncate font-semibold text-primary-50">
                        {name.trim() || "New agent"}
                    </p>
                    {title.trim() && (
                        <p className="truncate text-xs text-primary-300">
                            {title.trim()}
                        </p>
                    )}
                </div>
                {/* On a phone the actions share a row when both labels fit. */}
                <div className="flex flex-wrap gap-2 max-sm:w-full max-sm:*:flex-auto">
                    <Button
                        icon={Dices}
                        variant="secondary"
                        size="sm"
                        onClick={() =>
                            onChange(randomPicture({ color: color ?? "indigo", icon }))
                        }
                    >
                        Generate new
                    </Button>
                    <Button
                        icon={RotateCcw}
                        variant="secondary"
                        size="sm"
                        disabled={value.color === null && value.icon === null}
                        onClick={() => onChange({ color: null, icon: null })}
                    >
                        Automatic
                    </Button>
                </div>
            </div>
            <div role="radiogroup" aria-label="Colour" className={`mt-3 ${choiceGrid}`}>
                <PictureOption
                    name={`${group}-color`}
                    label="Automatic colour"
                    checked={value.color === null}
                    disabled={disabled}
                    onChange={() => onChange({ ...value, color: null })}
                    className={automaticTile}
                >
                    Auto
                </PictureOption>
                {(Object.keys(AGENT_COLORS) as MiraAgentColor[]).map((entry) => (
                    <PictureOption
                        key={entry}
                        name={`${group}-color`}
                        label={AGENT_COLORS[entry].label}
                        checked={value.color === entry}
                        disabled={disabled}
                        onChange={() => onChange({ ...value, color: entry })}
                        className={AGENT_COLORS[entry].className}
                    />
                ))}
            </div>
            <div
                role="radiogroup"
                aria-label="Icon"
                className={`mt-3 sm:pointer-fine:mt-1.5 ${choiceGrid}`}
            >
                <PictureOption
                    name={`${group}-icon`}
                    label="Automatic icon"
                    checked={value.icon === null}
                    disabled={disabled}
                    onChange={() => onChange({ ...value, icon: null })}
                    className={automaticTile}
                >
                    Auto
                </PictureOption>
                {(Object.keys(AGENT_ICONS) as MiraAgentIcon[]).map((entry) => {
                    const Symbol = AGENT_ICONS[entry].icon;
                    return (
                        <PictureOption
                            key={entry}
                            name={`${group}-icon`}
                            label={AGENT_ICONS[entry].label}
                            checked={value.icon === entry}
                            disabled={disabled}
                            onChange={() => onChange({ ...value, icon: entry })}
                            className="bg-primary-800 text-primary-100 hover:bg-primary-700"
                        >
                            <Symbol size={18} strokeWidth={2.25} />
                        </PictureOption>
                    );
                })}
            </div>
        </Fieldset>
    );
}
