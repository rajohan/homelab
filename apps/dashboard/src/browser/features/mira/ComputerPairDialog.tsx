import {
    ActionGroup,
    Button,
    CopyTextButton,
    ErrorNotice,
    FieldsForm,
    Modal,
    Notice,
    Timestamp,
} from "@homelab/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Check, MonitorSmartphone } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useExpired } from "../operations/useExpired";
import { useOperation } from "../operations/useOperation";
import { hasDesktopBridge, requestDesktop } from "./desktopClient";

/**
 * Issue a short-lived ticket through fresh human verification and keep it only in dialog state.
 * @returns Shared pairing form and one-time copy panel; closing discards the ticket from the browser.
 */
export function ComputerPairDialog({ onClose }: { readonly onClose: () => void }) {
    const [ticket, setTicket] = useState<{ token: string; expiresAt: string }>();
    const expired = useExpired(Date.parse(ticket?.expiresAt ?? ""));
    const queryClient = useQueryClient();
    const localPair = useMutation({
        mutationFn: (token: string) =>
            requestDesktop({ action: "pair", ticket: token, chat: true }),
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
    const showCode = ticket && (!expired || localPair.isPending);
    const canPairHere = hasDesktopBridge();
    const pairingInstruction = canPairHere
        ? "Select Pair this Windows PC to connect it to your account."
        : "Enter this code in the companion on the computer you want to pair. Keep it private.";
    return (
        <Modal
            title="Pair a computer"
            description={
                showCode
                    ? pairingInstruction
                    : "Give this computer a name you will recognize."
            }
            onClose={onClose}
            dismissible={!pair.isPending && !localPair.isPending}
        >
            {showCode ? (
                <div className="space-y-4">
                    {localPair.error && <ErrorNotice error={localPair.error} />}
                    <div className="flex items-start gap-2 rounded-lg border border-primary-700 bg-surface-card p-3">
                        <code className="min-w-0 flex-1 text-sm break-all">
                            {ticket.token}
                        </code>
                        <CopyTextButton text={ticket.token} label="Copy pairing code" />
                    </div>
                    <p className="text-sm text-primary-400">
                        Single use · Expires <Timestamp value={ticket.expiresAt} />
                    </p>
                    <p className="text-sm text-primary-300">
                        {canPairHere
                            ? "Pairing lets Mira see all displays and control this PC during direct chat tasks. Stop from Chat or the Windows tray."
                            : "Use Chat settings in the Windows app to allow computer use on an existing pairing."}
                    </p>
                    <ActionGroup>
                        <Button
                            icon={Check}
                            variant={canPairHere ? "secondary" : "primary"}
                            disabled={localPair.isPending}
                            onClick={onClose}
                        >
                            Done
                        </Button>
                        {canPairHere && (
                            <Button
                                icon={MonitorSmartphone}
                                busy={localPair.isPending}
                                onClick={() => {
                                    if (Date.parse(ticket.expiresAt) > Date.now())
                                        localPair.mutate(ticket.token);
                                }}
                            >
                                Pair this Windows PC
                            </Button>
                        )}
                    </ActionGroup>
                </div>
            ) : (
                <div className="space-y-4">
                    {ticket && (
                        <Notice tone="warning">
                            Pairing code expired. Create a new one.
                        </Notice>
                    )}
                    <FieldsForm
                        fields={[
                            {
                                name: "label",
                                label: "Computer name",
                                initial: pair.variables ?? "",
                                maximum: 80,
                            },
                        ]}
                        submitLabel="Create pairing code"
                        onCancel={onClose}
                        onSubmit={async (values) => {
                            localPair.reset();
                            await pair.mutateAsync(values.label ?? "");
                        }}
                    />
                </div>
            )}
        </Modal>
    );
}
