import type { MiraModel } from "@homelab/contracts/mira";
import { Select } from "@homelab/ui";
import type { RefObject } from "react";

import { type keptChoice, modelOptions } from "./modelChoices";

function paired(primary: string, detail: string) {
    return (
        <span className="flex flex-wrap items-baseline justify-between gap-x-2">
            <span>{primary}</span>
            <span className="text-xs text-primary-300">{detail}</span>
        </span>
    );
}

/** List the source and current model together before a choice is made.
 * @param props - Available models, saved preference and optional inherited choice.
 * @returns A shared primary model picker. The closed field stays compact.
 */
export function ModelSelect({
    models,
    inherit,
    ...field
}: {
    readonly models: readonly MiraModel[];
    readonly inherit?: ReturnType<typeof keptChoice> | undefined;
    readonly label: string;
    readonly value: string;
    readonly disabled: boolean;
    readonly triggerRef: RefObject<HTMLButtonElement | null>;
    readonly onChange: (value: string) => void;
}) {
    const options = modelOptions(models, field.value, inherit).map((option) =>
        option.selected && option.source
            ? {
                  ...option,
                  label: paired(option.label, option.selected),
                  selected: paired(option.selected, option.source),
              }
            : option
    );
    return <Select {...field} options={options} />;
}
