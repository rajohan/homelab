import type { MiraChatSettings } from "@homelab/contracts/mira";
import { Fieldset, Switch } from "@homelab/ui";

/**
 * Share operator-controlled memory, Knowledge and history preferences across Chat and Automations.
 * @returns Settings for future turns; the server enforces ownership and restricted automation scopes.
 */
export function RecallSettings({
    settings,
    onChange,
    disabled = false,
    restricted = false,
    hideLegend = false,
}: {
    readonly settings: MiraChatSettings;
    readonly onChange: (settings: MiraChatSettings) => void;
    readonly disabled?: boolean;
    readonly restricted?: boolean;
    readonly hideLegend?: boolean;
}) {
    return (
        <Fieldset legend="Context" hideLegend={hideLegend}>
            {restricted ? (
                <p className="text-sm text-primary-400">
                    Code changes use repository and task context. Memory, Knowledge and
                    conversation history are unavailable.
                </p>
            ) : (
                <>
                    <Switch
                        label="Use saved memory"
                        checked={settings.useMemory !== false}
                        disabled={disabled}
                        onChange={(useMemory) =>
                            onChange({
                                ...settings,
                                useMemory,
                                useKnowledge:
                                    settings.useKnowledge ?? settings.useMemory !== false,
                            })
                        }
                    />
                    <Switch
                        label="Use shared knowledge"
                        checked={settings.useKnowledge ?? settings.useMemory !== false}
                        disabled={disabled}
                        onChange={(useKnowledge) =>
                            onChange({ ...settings, useKnowledge })
                        }
                    />
                    <Switch
                        label="Use conversation history"
                        checked={settings.useHistory !== false}
                        disabled={disabled}
                        onChange={(useHistory) => onChange({ ...settings, useHistory })}
                    />
                </>
            )}
        </Fieldset>
    );
}
