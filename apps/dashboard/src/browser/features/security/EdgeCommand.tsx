import { CopyTextButton } from "@homelab/ui";

/** Show an operator command to run locally on Edge.
 * @param props - The recovery or enrollment action.
 * @returns The exact command and a control to copy it.
 */
export function EdgeCommand({ action }: { readonly action: "off" | "enroll" }) {
    const command = "sudo /usr/local/libexec/homelab-host edge-security " + action;
    return (
        <div className="mt-2 flex items-center gap-2 rounded-lg bg-surface-empty p-2 text-primary-100">
            <code className="min-w-0 flex-1 text-xs wrap-anywhere">{command}</code>
            <CopyTextButton
                iconOnly
                text={command}
                label={
                    action === "off"
                        ? "Copy emergency stop command"
                        : "Copy enrollment command"
                }
            />
        </div>
    );
}
