import type { MiraChatSettings } from "@homelab/contracts/mira";
import { ErrorNotice } from "@homelab/ui";
import type { ReactNode } from "react";

import { AgentField } from "./AgentField";
import { workSummary } from "./modelChoices";
import { ModelSettings } from "./ModelSettings";
import { useAgents } from "./useAgents";
import { useChatModels } from "./useChatModels";

/** Keep an explicit choice local to the task chat or automation and show inherited choices.
 * @returns An expandable set of execution preferences with the effective agent and model.
 */
export function WorkSettings({
    scope,
    settings,
    onChange,
    disabled,
    children,
    fallback,
}: {
    readonly scope: "Task" | "Automation";
    readonly settings: MiraChatSettings;
    readonly onChange: (value: MiraChatSettings) => void;
    readonly disabled: boolean;
    readonly fallback?: boolean;
    readonly children?: ReactNode;
}) {
    const models = useChatModels();
    const agents = useAgents();
    return (
        <details className="min-w-0 rounded-lg border border-primary-700">
            <summary className="cursor-pointer rounded-lg p-3 text-sm font-medium wrap-anywhere text-primary-200 focus-visible:outline-2 focus-visible:outline-accent-300">
                Agent and model
                <span className="mt-1 block text-xs font-normal text-primary-400">
                    {[
                        workSummary(settings, agents.data, models.data),
                        settings.serviceTier,
                        fallback && "Custom fallback",
                        settings.useMemory === false && "Memory off",
                        settings.useHistory === false && "History off",
                    ]
                        .filter(Boolean)
                        .join(" · ")}
                </span>
            </summary>
            <div className="space-y-4 border-t border-primary-700 p-3">
                {agents.error && <ErrorNotice error={agents.error} />}
                <AgentField
                    scope={scope}
                    settings={settings}
                    onChange={onChange}
                    disabled={disabled}
                />
                <ModelSettings
                    draft={settings}
                    setDraft={onChange}
                    models={models.data?.models ?? []}
                    fresh={models.isSuccess && models.data.fresh}
                    disabled={disabled}
                    label={`${scope} model`}
                />
                {children}
            </div>
        </details>
    );
}
