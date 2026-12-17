import { MultiSelect, Switch } from "@homelab/ui";
import { Box } from "lucide-react";
import { type ComponentProps, useRef } from "react";

import type { MaintenanceDraft } from "./maintenanceScope";

type Services = MaintenanceDraft["targets"][number]["services"];

/** Keep one explicit service scope per host, including when toggling the whole host on and off.
 * @param props - Host name, available services, selection and draft update.
 * @returns A named host row with an optional multi-select.
 */
export function MaintenanceTarget({
    name,
    options,
    value,
    onChange,
}: {
    readonly name: string;
    readonly options: ComponentProps<typeof MultiSelect>["options"];
    readonly value: Services;
    readonly onChange: (selection: Services) => void;
}) {
    const previous = useRef<string[]>([]);
    return (
        <div className="min-w-0 space-y-2 p-3">
            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1.5">
                <span className="text-sm font-semibold wrap-anywhere text-primary-100">
                    {name}
                </span>
                <Switch
                    className="ms-auto w-auto items-center gap-2"
                    label={
                        <span className="text-xs text-primary-300">
                            All services<span className="sr-only"> on {name}</span>
                        </span>
                    }
                    checked={value === "all"}
                    onChange={(all) => {
                        if (value !== "all") previous.current = value.only;
                        onChange(all ? "all" : { only: previous.current });
                    }}
                />
            </div>
            {value !== "all" && (
                <MultiSelect
                    hideLabel
                    label={`Services on ${name}`}
                    icon={Box}
                    options={options}
                    placeholder={
                        options.length > 0 ? "Choose services" : "No services listed"
                    }
                    value={value.only}
                    disabled={options.length === 0}
                    onChange={(only) => onChange({ only })}
                    description={
                        options.length === 0
                            ? "Choose all services or remove this host."
                            : undefined
                    }
                />
            )}
        </div>
    );
}
