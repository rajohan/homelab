import type { CalendarEvent } from "@homelab/contracts/miraCalendar";

import { FallbackModel } from "../mira/FallbackModel";
import { ModelSettings } from "../mira/ModelSettings";
import type { ModelChoices } from "../mira/useWorkChoices";

export type WakeSettings = NonNullable<CalendarEvent["miraReminderSettings"]>;

/** Model preferences for a single wake. The existing run owns its settings once queued.
 * @returns Only the choices supported by the calendar.
 */
export function WakeModelFields({
    choices,
    value,
    onChange,
    queued,
}: {
    readonly choices: ModelChoices;
    readonly value: WakeSettings;
    readonly onChange: (value: WakeSettings) => void;
    readonly queued: boolean;
}) {
    return (
        <div className="grid min-w-0 gap-3 border-t border-primary-700 pt-3 @min-[34rem]/inspector:grid-cols-2">
            <ModelSettings
                reminder
                label="Wake Mira model"
                choices={choices}
                disabled={queued}
                draft={{ ...value, serviceTier: null }}
                setDraft={({ model, effort, collaborationModel }) =>
                    onChange({
                        model,
                        effort,
                        fallbackModels: value.fallbackModels,
                        ...(collaborationModel && { collaborationModel }),
                    })
                }
            />
            <div className="min-w-0 peer-empty/effort:col-span-full">
                <FallbackModel
                    choices={choices}
                    value={value.fallbackModels}
                    onChange={(fallbackModels) => onChange({ ...value, fallbackModels })}
                    disabled={queued}
                />
            </div>
        </div>
    );
}
