import {
    ActionGroup,
    Button,
    CopyTextButton,
    ErrorNotice,
    FieldsForm,
    formatDateTime,
    Modal,
} from "@homelab/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Check, MonitorSmartphone } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { hasDesktopBridge, requestDesktop } from "./desktopClient";

/**
 * Issue a short-lived ticket through fresh human verification and keep it only in dialog state.
 * @returns Shared pairing form and one-time copy panel; closing discards the ticket from the browser.
 */
export function ComputerPairDialog({ onClose }: { readonly onClose: () => void }) {
    const [ticket, setTicket] = useState<{ token: string; expiresAt: string }>();
    const queryClient = useQueryClient();
    const localPair = useMutation({
        mutationFn: (token: string) => requestDesktop({ action: "pair", ticket: token }),
        onSuccess: (value) => {
            queryClient.setQueryData(["mira", "desktop"], value);
            onClose();
        },
        gcTime: 0,
    });
    const pair = useOperation(async (label: string, signal) => {
        const result = await api.mira.computers.pair.mutate({ label }, { signal });
        setTicket({ token: result.token, expiresAt: result.expiresAt });
        // The mutation cache must not retain the one-time secret after this dialog closes.
    });
    const canPairHere = hasDesktopBridge();
    const pairingInstruction = canPairHere
        ? "Select Pair this Windows PC to connect it to your account."
        : "Enter this code in the companion on the computer you want to pair. Keep it private.";
    return (
        <Modal
            title="Pair a computer"
            description={
                ticket
                    ? pairingInstruction
                    : "Give this computer a name you will recognize."
            }
            onClose={onClose}
            dismissible={!pair.isPending && !localPair.isPending}
        >
            {ticket ? (
                <div className="space-y-4">
                    {localPair.error && <ErrorNotice error={localPair.error} />}
                    <div className="flex items-start gap-2 rounded-lg border border-primary-700 bg-surface-card p-3">
                        <code className="min-w-0 flex-1 text-sm break-all">
                            {ticket.token}
                        </code>
                        <CopyTextButton text={ticket.token} label="Copy pairing code" />
                    </div>
                    <p className="text-sm text-primary-400">
                        Single use · Expires {formatDateTime(ticket.expiresAt)}
                    </p>
                    <p className="text-sm text-primary-300">
                        Pairing connects this computer to your account. Screen and input
                        access require a separate permission.
                    </p>
                    <ActionGroup>
                        <Button
                            icon={Check}
                            variant={canPairHere ? "secondary" : "primary"}
                            onClick={onClose}
                        >
                            Done
                        </Button>
                        {canPairHere && (
                            <Button
                                icon={MonitorSmartphone}
                                busy={localPair.isPending}
                                onClick={() => {
                                    if (Date.parse(ticket.expiresAt) <= Date.now()) {
                                        setTicket(undefined);
                                        return;
                                    }
                                    localPair.mutate(ticket.token);
                                }}
                            >
                                Pair this Windows PC
                            </Button>
                        )}
                    </ActionGroup>
                </div>
            ) : (
                <FieldsForm
                    fields={[{ name: "label", label: "Computer name", maximum: 80 }]}
                    submitLabel="Create pairing code"
                    onCancel={onClose}
                    onSubmit={async (values) => {
                        await pair.mutateAsync(values.label ?? "");
                    }}
                />
            )}
        </Modal>
    );
}
