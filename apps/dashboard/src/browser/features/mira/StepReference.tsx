import type { MiraStepTarget } from "@homelab/contracts/mira";
import { IconButton } from "@homelab/ui";
import { CornerDownRight, X } from "lucide-react";

/** Show the public step exactly as selected, even after the plan changes.
 * @param props - Step, optional composer warning and draft-only removal action.
 * @returns The reference in a message or above a draft.
 */
export function StepReference({
    step,
    warning,
    onRemove,
    disabled,
}: {
    readonly step: MiraStepTarget["step"];
    readonly warning?: string | undefined;
    readonly onRemove?: () => void;
    readonly disabled?: boolean;
}) {
    return (
        <div
            data-step-reference={step.number}
            className="mb-1 flex min-w-0 items-start gap-2 rounded-lg border-l-2 border-accent-400 bg-accent-400/8 pl-2.5 text-xs"
        >
            <CornerDownRight
                aria-hidden="true"
                size={14}
                className="mt-2.5 shrink-0 text-accent-300"
            />
            <div className="min-w-0 flex-1 py-2 leading-5 wrap-anywhere text-primary-200">
                <span className="mr-2 font-semibold text-accent-300">
                    Step {step.number}
                </span>
                {step.label}
                {warning && <output className="block text-amber-300">{warning}</output>}
            </div>
            {onRemove && (
                <IconButton
                    label="Remove step reference"
                    icon={X}
                    size="sm"
                    onClick={onRemove}
                    disabled={!!disabled}
                />
            )}
        </div>
    );
}
