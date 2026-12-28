import type { MiraChatSettings } from "@homelab/contracts/mira";
import { FormField, Select } from "@homelab/ui";
import { UsersRound } from "lucide-react";

import { modelOptions } from "./modelChoices";
import type { ModelChoices } from "./useWorkChoices";

/** Pair a specific second model with this job's lead. Clearing it also works offline.
 * @returns One explicit opt-in shared by conversations, tasks, schedules and reminders.
 */
export function PartnerModel({
    choices: { models, fresh },
    draft,
    setDraft,
    lead,
    disabled,
}: {
    readonly choices: ModelChoices;
    readonly draft: MiraChatSettings;
    readonly setDraft: (settings: MiraChatSettings) => void;
    readonly lead: string | null | undefined;
    readonly disabled: boolean;
}) {
    const { collaborationModel: current, ...single } = draft;
    const options = modelOptions(
        models.filter((model) => model.model !== lead),
        current,
        { value: "", label: "Off" },
        "partner"
    ).map((option) =>
        option.source
            ? {
                  ...option,
                  disabled: !fresh || !!option.disabled,
                  label: (
                      <span className="flex min-w-0 items-center justify-between gap-2">
                          <span className="truncate">{option.label}</span>
                          <span className="shrink-0 text-xs text-primary-400">
                              {option.source}
                          </span>
                      </span>
                  ),
              }
            : option
    );
    return (
        <FormField
            label={
                <span className="inline-flex items-center gap-1.5">
                    Collaboration
                    {current && (
                        <UsersRound
                            size={14}
                            className="text-accent-300"
                            aria-hidden="true"
                        />
                    )}
                </span>
            }
        >
            <Select
                label="Partner model"
                value={current ?? ""}
                disabled={disabled || (!current && (!fresh || options.length < 2))}
                options={options}
                onChange={(model) =>
                    setDraft(model ? { ...single, collaborationModel: model } : single)
                }
            />
        </FormField>
    );
}
