import {
    Badge,
    EmptyState,
    ErrorNotice,
    Notice,
    PageHeader,
    QueryStatus,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Inbox, Mail as MailIcon } from "lucide-react";

import { api } from "../api/client";
import { MailInbox } from "../features/mail/MailInbox";
import { MiraControlButton } from "../features/mira/MiraControlButton";
import { pauseDetails, useEnableControl } from "../features/mira/useEnableControl";

/** Keep the operator's mailbox controls beside the actual inbox.
 * @returns The mailbox while access is current, otherwise the relevant recovery action.
 */
export function Mail() {
    const controls = useQuery({
        queryKey: ["operations", "mira", "controls"],
        queryFn: ({ signal }) => api.mira.controls.list.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const status = useQuery({
        queryKey: ["operations", "mira", "integrations"],
        queryFn: ({ signal }) => api.mira.integrations.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const enable = useEnableControl();
    const mail = status.data?.find((x) => x.key === "integration:agentmail");
    const control = controls.data?.find((x) => x.key === "integration:agentmail");
    const checked = controls.isSuccess && status.isSuccess;
    const active = checked && control?.enabled && mail?.configured;
    const pause = pauseDetails(control);
    function connection() {
        if (!mail?.configured) return "Not configured";
        if (!control) return "Unavailable";
        if (!control.enabled) return "Paused";
        if (!mail.ready) return "Offline";
        return mail.message ? "Needs attention" : "Connected";
    }
    const state = connection();
    const fallbackTone = active ? "warning" : "neutral";
    return (
        <>
            <PageHeader
                icon={MailIcon}
                title="Mail"
                accessory={
                    checked && (
                        <Badge tone={state === "Connected" ? "positive" : fallbackTone}>
                            {state}
                        </Badge>
                    )
                }
                actions={
                    checked &&
                    control &&
                    (control.enabled || mail?.configured) && (
                        <MiraControlButton
                            control={control}
                            title="Mail"
                            enable={enable}
                            disabled={!control.enabled && !mail?.ready}
                        />
                    )
                }
            />
            <div className="mb-4 min-w-0 space-y-4 empty:hidden">
                <QueryStatus query={controls} label="Checking mailbox access…" />
                {!controls.isPending && (
                    <QueryStatus query={status} label="Connecting to mail…" />
                )}
                {enable.error && <ErrorNotice error={enable.error} />}
                {checked && active && mail.message && (
                    <Notice tone="warning">{mail.message}</Notice>
                )}
            </div>
            {checked && active && control ? (
                <MailInbox
                    key={control.version}
                    management={controls.data?.find((x) => x.key === "mail:manage")}
                />
            ) : (
                checked && (
                    <EmptyState
                        icon={Inbox}
                        title={
                            state === "Paused" ? "Mail is paused" : "Mailbox unavailable"
                        }
                        description={
                            pause ||
                            mail?.message ||
                            "Connect a mailbox to this account to read and send email."
                        }
                    />
                )
            )}
        </>
    );
}
