import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { isCancellation, type ToastMessage } from "@homelab/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Undo2 } from "lucide-react";
import { useState } from "react";

import { api, requiresStepUp } from "../../api/client";
import { useIdentityClient } from "../../identity/IdentityClientContext";
import type { MailAction, MailControls } from "./MailActions";

type Change = ToolContracts["mira_mail_organize"]["input"];
const moves: Partial<Record<MailAction, { message: string; undo: MailAction }>> = {
    archive: { message: "Message archived.", undo: "moveToInbox" },
    moveToInbox: { message: "Moved to Inbox.", undo: "archive" },
    trash: { message: "Moved to Trash.", undo: "restore" },
    restore: { message: "Message restored.", undo: "trash" },
};

/** Keep the message list and open conversation on the same copy of each label.
 * @param inboxId - The current server-selected mailbox.
 * @param enabled - Whether the server can organize this inbox.
 * @param onMove - Close details if the selected message moved out of the current view.
 * @returns Controls shared by the list and conversation and a reversible move notification.
 */
export function useMailActions(
    inboxId: string | undefined,
    enabled: boolean,
    onMove: (messageId: string, action: MailAction) => void
) {
    const client = useQueryClient();
    const identity = useIdentityClient();
    const [dismissed, setDismissed] = useState(0);
    const mutation = useMutation({
        mutationFn: (input: Change) =>
            identity.verifiedOperation(
                (signal) => api.mira.mail.organize.mutate(input, { signal }),
                requiresStepUp
            ),
        retry: false,
        onSuccess: (_, input) => {
            if (moves[input.action]) onMove(input.messageId, input.action);
        },
        // Even a lost response can mean the provider accepted the change.
        onSettled: () => client.invalidateQueries({ queryKey: ["operations", "mail"] }),
    });
    const controls: MailControls | undefined =
        enabled && inboxId
            ? {
                  pending: mutation.isPending ? mutation.variables.messageId : undefined,
                  change: (messageId, action) => {
                      if (!mutation.isPending)
                          mutation.mutate({ inboxId, messageId, action });
                  },
              }
            : undefined;
    const { submittedAt: id, variables, error } = mutation;
    let toast: ToastMessage | undefined;
    if (id !== dismissed && error) {
        toast = {
            id,
            tone: isCancellation(error) ? "neutral" : "danger",
            message:
                error.message ||
                "Could not confirm the mail change. Refresh before trying again.",
        };
    }
    const move = variables && moves[variables.action];
    if (id !== dismissed && mutation.isSuccess && move) {
        toast = {
            id,
            message: move.message,
            tone: "positive",
            action: {
                icon: Undo2,
                label: "Undo",
                onSelect: () => mutation.mutate({ ...variables, action: move.undo }),
            },
        };
    }
    return { controls, toast, dismiss: () => setDismissed(id) };
}
