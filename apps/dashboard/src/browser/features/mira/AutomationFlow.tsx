import type { MiraAutomation } from "@homelab/contracts/mira";
import { Fieldset, Notice, QueryStatus, Select } from "@homelab/ui";
import { Workflow } from "lucide-react";

import { FlowPath } from "./FlowPath";
import { useAgents } from "./useAgents";
import { useFlows } from "./useFlows";

type Pin = NonNullable<MiraAutomation["flow"]>;
const key = (pin: Pin) => pin.id + "@" + pin.version;

/** Pin an operator-selected flow revision without turning the run into a manual assignment.
 * @param props - Saved flow reference or a change callback when shown in the editor.
 * @returns The work and review order, with explicit reselection after edits. */
export function AutomationFlow({
    pin,
    onChange,
    disabled = false,
    selfReview = false,
}: {
    readonly pin: MiraAutomation["flow"];
    readonly onChange?: (pin: Pin | undefined) => void;
    readonly disabled?: boolean;
    readonly selfReview?: boolean;
}) {
    const flows = useFlows();
    const agents = useAgents();
    const choices = (flows.data ?? []).map((flow) => ({
        value: key(flow),
        label: flow.name,
        icon: Workflow,
    }));
    const current = flows.data?.find((flow) => flow.id === pin?.id);
    const connected = current && current.version === pin?.version ? current : undefined;
    const stale = pin && !connected && flows.isSuccess;
    const selected = pin ? key(pin) : "";
    if (pin && !connected)
        choices.push({
            value: selected,
            label: flows.isPending ? "Loading…" : "Previous revision",
            icon: Workflow,
        });
    return (
        <div className="space-y-2">
            {onChange ? (
                <Fieldset legend="Specialist flow">
                    <Select
                        label="Specialist flow"
                        disabled={disabled || !flows.isSuccess || choices.length === 0}
                        value={selected}
                        options={[{ value: "", label: "Lead agent only" }, ...choices]}
                        onChange={(value) => {
                            const flow = flows.data?.find((item) => key(item) === value);
                            if (flow || !value)
                                onChange(
                                    flow
                                        ? { id: flow.id, version: flow.version }
                                        : undefined
                                );
                        }}
                    />
                </Fieldset>
            ) : (
                (connected || stale) && (
                    <div className="flex items-center gap-2 text-sm font-medium wrap-anywhere">
                        <Workflow
                            className="shrink-0 text-accent-300"
                            size={16}
                            aria-hidden="true"
                        />
                        {connected?.name ?? "Previous flow revision"}
                    </div>
                )
            )}
            {onChange && flows.isSuccess && choices.length === 0 && (
                <p className="text-sm text-primary-400">
                    Create a flow in Settings → Agents and models.
                </p>
            )}
            {stale && onChange && (
                <Notice tone="warning">
                    The saved flow changed. Review its current steps before selecting it
                    again.
                </Notice>
            )}
            {(connected || (onChange && current)) && current && (
                <FlowPath steps={current.steps} agents={agents.data ?? []} />
            )}
            <QueryStatus query={flows} label="Loading flows…" source="Flows" />
            {selfReview && (
                <Notice tone="warning">
                    Choose a lead who does not review this code change.
                </Notice>
            )}
        </div>
    );
}
