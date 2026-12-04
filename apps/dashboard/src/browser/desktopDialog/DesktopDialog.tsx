import { ActionGroup, Button, Modal } from "@homelab/ui";
import { Check, Download, Info, RefreshCw, WifiOff, X } from "lucide-react";

export interface DesktopDialogState {
    readonly session: number;
    readonly revision: number;
    readonly kind: "offer" | "progress" | "notice" | "recovery";
    readonly offline?: boolean;
    readonly title: string;
    readonly detail: string;
}

const actions = {
    offer: { icon: X, label: "Later", headingIcon: Download },
    progress: { icon: X, label: "Hide", headingIcon: Download },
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
            <output
                data-autofocus
                tabIndex={-1}
                className="block text-sm leading-6 text-primary-200 outline-none"
            >
                {state.kind === "progress" ? state.title : state.detail}
            </output>
        </Modal>
    );
}
