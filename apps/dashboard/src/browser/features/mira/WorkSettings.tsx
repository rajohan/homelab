import type { MiraChatSettings } from "@homelab/contracts/mira";
import { QueryStatus } from "@homelab/ui";
import { ChevronDown } from "lucide-react";
import type { ReactNode } from "react";

import { AgentField } from "./AgentField";
import { workSummary } from "./modelChoices";
import { ModelSettings } from "./ModelSettings";
import type { WorkChoices } from "./useWorkChoices";

/** Keep an explicit choice local to the task chat or automation and show inherited choices.
 * @returns An expandable set of execution preferences with the effective agent and model.
 */
export function WorkSettings({
    choices,
    scope,
    settings,
    onChange,
    disabled,
    children,
    fallback,
}: {
    readonly choices: WorkChoices;
    readonly scope: "Task" | "Automation";
    readonly settings: MiraChatSettings;
    readonly onChange: (value: MiraChatSettings) => void;
    readonly disabled: boolean;
    readonly fallback?: boolean;
    readonly children?: ReactNode;
}) {
    const { catalog, agents } = choices;
    return (
        <details className="group/work min-w-0 rounded-lg border border-primary-700 bg-surface-card">
            <summary className="flex cursor-pointer list-none items-start gap-2 rounded-lg bg-surface-heading p-3 text-sm font-medium wrap-anywhere text-primary-100 group-open/work:rounded-b-none hover:text-white focus-visible:outline-2 focus-visible:outline-accent-300 [&::-webkit-details-marker]:hidden">
                <span className="min-w-0 flex-1">
                    {scope === "Automation" ? "Lead agent and model" : "Agent and model"}
                    <span className="mt-1 block text-xs font-normal text-primary-400">
                        {[
                            workSummary(settings, agents.data, catalog.data),
                            settings.serviceTier,
                            fallback && "Custom fallback",
                            settings.useMemory === false && "Memory off",
                            (settings.useKnowledge ?? settings.useMemory) === false &&
                                "Knowledge off",
                            settings.useHistory === false && "History off",
                        ]
                            .filter(Boolean)
                            .join(" · ")}
                    </span>
                </span>
                <ChevronDown
                    size={16}
                    aria-hidden="true"
                    className="mt-0.5 shrink-0 text-primary-400 group-open/work:rotate-180"
                />
            </summary>
            <div className="space-y-4 border-t border-primary-700 p-3">
                <QueryStatus query={agents} label="Loading agents…" source="Agents" />
                <AgentField
                    choices={choices}
                    scope={scope}
                    settings={settings}
                    onChange={onChange}
                    disabled={disabled}
                />
                <ModelSettings
                    draft={settings}
                    setDraft={onChange}
                    choices={choices}
                    disabled={disabled}
                    label={`${scope} model`}
                />
                {children}
            </div>
        </details>
    );
}
