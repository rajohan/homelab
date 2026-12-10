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
 * Choose an agent's picture: a colour and an icon, each automatic unless chosen, with a
 * random pick and a way back to the automatic picture.
 * @returns The preview and the colour and icon choices.
 */
export function AgentPictureField({
    agent,
    value,
    disabled = false,
    onChange,
}: {
    /** The saved agent the automatic picture is drawn from; a new agent has none yet. */
    readonly agent: string | undefined;
    readonly value: PictureChoice;
    readonly disabled?: boolean;
    readonly onChange: (value: PictureChoice) => void;
}) {
    const automatic = agent ? agentPicture({ id: agent }) : undefined;
    const color = value.color ?? automatic?.color;
    const icon = value.icon ?? automatic?.icon ?? "bot";
    const Icon = AGENT_ICONS[icon].icon;
    const name = useId();
    return (
        <Fieldset
            legend="Picture"
            disabled={disabled}
            description={
                agent
                    ? "Automatic picks a colour and icon from the agent."
                    : "Automatic picks a colour and icon from the agent once it is saved."
            }
        >
            <div className="flex flex-wrap items-center gap-3">
                <span
                    aria-hidden="true"
                    className={`grid size-12 shrink-0 place-items-center rounded-xl text-white ${color ? AGENT_COLORS[color].className : "border border-dashed border-primary-500 bg-primary-800"}`}
                >
                    <Icon size={28} strokeWidth={2.25} />
                </span>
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
                    variant="ghost"
                    size="sm"
                    disabled={value.color === null && value.icon === null}
                    onClick={() => onChange({ color: null, icon: null })}
                >
                    Automatic
                </Button>
            </div>
            <div
                role="radiogroup"
                aria-label="Colour"
                className="mt-3 flex flex-wrap gap-2"
            >
                <PictureOption
                    name={`${name}-color`}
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
                        name={`${name}-color`}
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
                className="mt-3 flex flex-wrap gap-2"
            >
                <PictureOption
                    name={`${name}-icon`}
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
                            name={`${name}-icon`}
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
