import type { HttpContracts } from "@homelab/contracts/generated/http";
import { ActionGroup, Button, Modal } from "@homelab/ui";
import { Check, Clock3, Download, EyeOff, Info, RefreshCw, WifiOff } from "lucide-react";

import { WindowsUpdateProgress } from "./WindowsUpdateProgress";

type DesktopDialogState = Exclude<
    NonNullable<HttpContracts["desktopDialog"]["output"]>,
    { kind: "consent" }
>;

const actions = {
    offer: { icon: Clock3, label: "Later", headingIcon: Download },
    progress: { icon: EyeOff, label: "Hide", headingIcon: Download },
    notice: { icon: Check, label: "Done", headingIcon: Info },
    recovery: { icon: RefreshCw, label: "Try again", headingIcon: Info },
} as const;

/** Display a shell-owned update or notice with the dashboard dialog and actions.
 * @returns The dialog for the current Windows operation.
 */
export function DesktopDialog({
    state,
    onAction,
}: {
    readonly state: DesktopDialogState;
    readonly onAction: (action: "dismiss" | "accept" | "retry") => void;
}) {
    const offer = state.kind === "offer";
    const recovery = state.kind === "recovery";
    const action = actions[state.kind];
    const dismiss = () => onAction("dismiss");
    return (
        <Modal
            title={state.kind === "progress" ? "Homelab update" : state.title}
            icon={recovery && state.offline ? WifiOff : action.headingIcon}
            onClose={dismiss}
            dismissible={!recovery}
            footer={
                <ActionGroup stretch={!recovery}>
                    <Button
                        icon={action.icon}
                        variant={offer ? "secondary" : "primary"}
                        onClick={recovery ? () => onAction("retry") : dismiss}
                    >
                        {action.label}
                    </Button>
                    {offer && (
                        <Button icon={Download} onClick={() => onAction("accept")}>
                            Update and reopen
                        </Button>
                    )}
                </ActionGroup>
            }
        >
            <div
                data-autofocus
                tabIndex={-1}
                className="block text-sm leading-6 text-primary-200 outline-none"
            >
                {state.kind === "progress" ? (
                    <WindowsUpdateProgress label={state.title} percent={state.percent} />
                ) : (
                    <output>{state.detail}</output>
                )}
            </div>
        </Modal>
    );
}
