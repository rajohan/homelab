import { Button, Fieldset, FormField, Input, Select, Switch } from "@homelab/ui";
import { FlaskConical } from "lucide-react";
import { useState } from "react";

import type { Sample } from "./AutomationPreview";
import {
    type Investigation,
    operationsEvents,
    type Rule,
    severities,
} from "./automationSchedule";

/** Try a matching or non-matching resource with the actual Rust condition evaluator.
 * @param props - Event, configured limits and callback for synthetic data only.
 * @returns A scoped trigger simulator that never changes the saved definition. */
export function ObservationSample({
    event,
    rule,
    onTest,
    busy,
}: {
    readonly event: Investigation;
    readonly rule: Rule;
    readonly onTest: (sample?: Sample) => void;
    readonly busy: boolean;
}) {
    const [target, setTarget] = useState(rule.target || operationsEvents[event].example);
    const [severity, setSeverity] =
        useState<NonNullable<Rule["minimumSeverity"]>>("error");
    const [used, setUsed] = useState(
        String(Math.min(100, (rule.thresholdPercent ?? 85) + 1))
    );
    const [cleared, setCleared] = useState(false);
    const issue = event.startsWith("incident_");
    const storage = event === "storage_threshold";
    const clearable = event !== "job_failed" && event !== "incident_resolved";
    const invalid =
        !target.trim() ||
        (storage &&
            (!used ||
                Number(used) > 100 ||
                Number(used) < 0 ||
                !Number.isInteger(Number(used))));
    return (
        <div className="space-y-3">
            <FormField label="Sample resource">
                <Input
                    value={target}
                    maxLength={160}
                    onChange={(e) => {
                        setTarget(e.target.value);
                        onTest();
                    }}
                />
            </FormField>
            {issue && (
                <Fieldset legend="Sample severity">
                    <Select
                        label="Sample severity"
                        value={severity}
                        options={severities}
                        onChange={(next) => {
                            setSeverity(next);
                            onTest();
                        }}
                    />
                </Fieldset>
            )}
            {storage && (
                <FormField label="Sample usage (%)">
                    <Input
                        type="number"
                        min={0}
                        max={100}
                        value={used}
                        onChange={(e) => {
                            setUsed(e.target.value);
                            onTest();
                        }}
                    />
                </FormField>
            )}
            {clearable && (
                <Switch
                    label="Cleared before the run"
                    checked={cleared}
                    onChange={(next) => {
                        setCleared(next);
                        onTest();
                    }}
                />
            )}
            <Button
                fullWidth
                variant="secondary"
                icon={FlaskConical}
                busy={busy}
                disabled={invalid}
                onClick={() =>
                    onTest({
                        kind: "event",
                        event,
                        observation: {
                            target,
                            severity: issue ? severity : null,
                            usedPercent: storage ? Number(used) : null,
                            cleared,
                        },
                    })
                }
            >
                Test
            </Button>
        </div>
    );
}
