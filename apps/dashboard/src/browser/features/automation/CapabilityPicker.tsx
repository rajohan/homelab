import { type Capability, capabilityDetails } from "@homelab/contracts/operations";
import { Button, Fieldset, Switch } from "@homelab/ui";
import { ListChecks, ListX } from "lucide-react";

/**
 * Select precise, server-enforced API permissions without implicitly granting dependencies.
 * @returns Grouped permission switches with descriptions and explicit bulk selection.
 */
export function CapabilityPicker({
    available,
    value,
    onChange,
}: {
    readonly available: readonly Capability[];
    readonly value: readonly Capability[];
    readonly onChange: (value: Capability[]) => void;
}) {
    const groups = [
        ...new Set(available.map((capability) => capabilityDetails[capability].group)),
    ];
    return (
        <Fieldset legend="Permissions" hideLegend>
            <div className="grid grid-cols-2 gap-2">
                <Button
                    icon={ListChecks}
                    size="sm"
                    variant="secondary"
                    onClick={() => onChange([...available])}
                >
                    Select all
                </Button>
                <Button
                    icon={ListX}
                    size="sm"
                    variant="secondary"
                    onClick={() => onChange([])}
                >
                    Clear selection
                </Button>
            </div>
            {groups.map((group) => (
                <div
                    key={group}
                    className="space-y-3 rounded-lg border border-primary-700 bg-surface-card p-3"
                >
                    <h4 className="text-sm font-semibold">{group}</h4>
                    {available
                        .filter(
                            (capability) => capabilityDetails[capability].group === group
                        )
                        .map((capability) => (
                            <Switch
                                key={capability}
                                label={capabilityDetails[capability].label}
                                description={capabilityDetails[capability].description}
                                checked={value.includes(capability)}
                                onChange={(checked) =>
                                    onChange(
                                        checked
                                            ? [...value, capability]
                                            : value.filter(
                                                  (entry) => entry !== capability
                                              )
                                    )
                                }
                            />
                        ))}
                </div>
            ))}
        </Fieldset>
    );
}
