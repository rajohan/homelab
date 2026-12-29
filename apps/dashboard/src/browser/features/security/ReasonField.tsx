import { FormField, Input } from "@homelab/ui";

/** Ask why, as it will stand in the security history on Edge.
 * @param props - The current text and its setter.
 * @returns A required single-line field.
 */
export function ReasonField({
    value,
    onChange,
}: {
    readonly value: string;
    readonly onChange: (value: string) => void;
}) {
    return (
        <FormField label="Reason">
            <Input
                value={value}
                maxLength={500}
                required
                onChange={(event) => onChange(event.target.value)}
            />
        </FormField>
    );
}
