import { KeyRound } from "lucide-react";

import { Button, SectionPanel, SuccessNotice } from "../../../../index";
import type { AccountPanelProps } from "../../types";

/**
 * Present the password action separately from the recovery email and second factors.
 * @returns Password guidance and action-local feedback.
 */
export function PasswordPanel({ onAction, notice }: AccountPanelProps) {
    return (
        <SectionPanel
            compactActions={false}
            id="account-password"
            title="Account password"
            description="Changing your password signs out all other sessions. For a reset, use the short-lived link sent by email."
            icon={KeyRound}
            actions={
                <Button
                    icon={KeyRound}
                    size="sm"
                    variant="secondary"
                    onClick={() => onAction("password")}
                >
                    Change password
                </Button>
            }
        >
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
        </SectionPanel>
    );
}
