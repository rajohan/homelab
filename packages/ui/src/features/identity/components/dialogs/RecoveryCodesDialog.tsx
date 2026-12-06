import { Check, Download } from "lucide-react";

import { Button, CopyTextButton, Modal } from "../../../../index";
import { downloadRecoveryCodes } from "../../lib/downloadRecoveryCodes";

/**
 * Display newly issued one-use recovery codes with explicit copy and download actions.
 * @param props - The dialog's properties.
 * @param props.codes - The codes to show.
 * @param props.onClose - Called when the dialog closes, which discards the codes.
 * @param props.confirmOnly - Close only with "I saved the codes", not with Escape, the
 * backdrop or a close button.
 * @returns A one-time presentation; closing it discards the displayed codes.
 */
export function RecoveryCodesDialog({
    codes,
    onClose,
    confirmOnly = false,
}: {
    readonly codes: readonly string[];
    readonly onClose: () => void;
    readonly confirmOnly?: boolean;
}) {
    return (
        <Modal
            title="Save your recovery codes"
            onClose={onClose}
            dismissible={!confirmOnly}
            description="These codes are shown only once. Each code can be used once. Store them offline or in your password manager."
        >
            <ul className="grid min-w-0 grid-cols-1 gap-2">
                {codes.map((code) => (
                    <li key={code}>
                        <code className="block min-w-0 rounded-lg border border-primary-700 bg-surface-card p-2 text-center font-mono text-sm break-all whitespace-normal text-primary-100 select-all">
                            {code}
                        </code>
                    </li>
                ))}
            </ul>
            {/* As wide as the codes: one row where the labels fit on one line, otherwise
                a stack. Labels never wrap. */}
            <div className="@container mt-4">
                <div className="grid grid-cols-1 gap-2 whitespace-nowrap @md:grid-cols-[1fr_1fr_auto]">
                    <CopyTextButton label="Copy recovery codes" text={codes.join("\n")} />
                    <Button
                        variant="secondary"
                        size="sm"
                        onClick={() => downloadRecoveryCodes(codes)}
                    >
                        <Download aria-hidden="true" className="size-4" />
                        Download
                    </Button>
                    <Button icon={Check} size="sm" onClick={onClose}>
                        I saved the codes
                    </Button>
                </div>
            </div>
        </Modal>
    );
}
