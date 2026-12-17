import { Badge, Fieldset, FormField, Input, Select } from "@homelab/ui";
import { ScanSearch } from "lucide-react";

import {
    type Investigation,
    operationsEvents,
    type Rule,
    severities,
} from "./automationSchedule";
import { InvestigationFlow } from "./InvestigationFlow";

/** Set the observation scope and automatic investigation cadence shared by saved and draft triggers.
 * @param props - Event-specific fields, current limits and replacement callback.
 * @returns Bounded inputs for one read-only dashboard rule. */
export function AutomationConditions({
    event,
    rule,
    onChange,
}: {
    readonly event: Investigation;
    readonly rule: Rule;
    readonly onChange: (next: Rule) => void;
}) {
    const item = operationsEvents[event];
    return (
        <div className="space-y-3 rounded-xl border border-primary-700 bg-primary-900/60 p-3">
            <div className="flex flex-wrap items-center justify-between gap-2 text-sm font-medium">
                <span className="flex items-center gap-2">
                    <ScanSearch
                        size={16}
                        aria-hidden="true"
                        className="shrink-0 text-accent-300"
                    />
                    Investigation
                </span>
                <Badge>Read only</Badge>
            </div>
            <FormField
                label={
                    event === "job_failed" ? "Job action or label" : "Host or resource"
                }
            >
                <Input
                    maxLength={160}
                    value={rule.target}
                    placeholder={`Any · e.g. ${item.example}`}
                    onChange={(e) => onChange({ ...rule, target: e.target.value })}
                />
            </FormField>
            {event.startsWith("incident_") && (
                <Fieldset legend="Minimum severity">
                    <Select
                        label="Minimum severity"
                        options={severities}
                        value={rule.minimumSeverity ?? "info"}
                        onChange={(minimumSeverity) =>
                            onChange({ ...rule, minimumSeverity })
                        }
                    />
                </Fieldset>
            )}
            {event === "storage_threshold" && (
                <FormField label="Usage threshold (%)">
                    <Input
                        required
                        type="number"
                        min={1}
                        max={100}
                        value={rule.thresholdPercent || ""}
                        onChange={(e) =>
                            onChange({
                                ...rule,
                                thresholdPercent: Number(e.target.value),
                            })
                        }
                    />
                </FormField>
            )}
            <div className="grid gap-3 @min-[24rem]/record-editor:grid-cols-2">
                <FormField label="Delay (minutes)">
                    <Input
                        type="number"
                        required
                        min={0}
                        max={720}
                        value={rule.delayMinutes}
                        onChange={(e) =>
                            onChange({ ...rule, delayMinutes: Number(e.target.value) })
                        }
                    />
                </FormField>
                <FormField label="Between runs (minutes)">
                    <Input
                        type="number"
                        required
                        min={0}
                        max={1440}
                        value={rule.cooldownMinutes}
                        onChange={(e) =>
                            onChange({ ...rule, cooldownMinutes: Number(e.target.value) })
                        }
                    />
                </FormField>
            </div>
            <InvestigationFlow
                pin={rule.flow}
                onChange={(pin) => {
                    const next = { ...rule };
                    if (pin) next.flow = pin;
                    else delete next.flow;
                    onChange(next);
                }}
            />
        </div>
    );
}
