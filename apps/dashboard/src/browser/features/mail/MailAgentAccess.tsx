import type { MiraSwitch } from "@homelab/contracts/mira";
import { ErrorNotice, Popover, Switch } from "@homelab/ui";
import { Bot, ChevronDown } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/** Grant reversible organization for the mailbox shown, without changing send access.
 * @param props - The verified inbox, the current permission and label availability.
 * @returns The address and the owner's single mailbox permission control.
 */
export function MailAgentAccess({
    inboxId,
    control,
    canOrganize,
}: {
    readonly inboxId: string;
    readonly control: MiraSwitch;
    readonly canOrganize: boolean;
}) {
    const update = useOperation(async (enabled: boolean, signal) => {
        await api.mira.controls.setEnabled.mutate(
            {
                key: control.key,
                version: control.version,
                enabled,
                inboxId,
                reason: enabled ? null : "Require approval for mail changes.",
                until: null,
            },
            { signal }
        );
        return control.version;
    });
    // Keep the action locked until the refreshed control replaces this version.
    const accepted = update.isSuccess && update.data === control.version;
    return (
        <Popover
            anchor="bottom start"
            triggerStyle="label"
            triggerClassName="min-h-11 min-w-0 justify-start gap-2 -mx-1 px-1 text-sm"
            panelClassName="w-[min(23rem,calc(100vw-1rem))]"
            label={"Agent permissions for " + inboxId}
            trigger={
                <>
                    <Bot
                        size={18}
                        aria-hidden="true"
                        className="shrink-0 text-accent-300 @max-[19rem]/mail:hidden"
                    />
                    <bdi className="truncate">{inboxId}</bdi>
                    <ChevronDown
                        size={14}
                        className="shrink-0 text-primary-400"
                        aria-hidden="true"
                    />
                </>
            }
        >
            <div className="min-h-0 space-y-3 overflow-y-auto overscroll-contain p-1">
                <bdi className="block text-sm font-medium wrap-anywhere">{inboxId}</bdi>
                <Switch
                    label="Let agents organize mail"
                    description="Allow labels, Archive, Trash and Restore without individual approvals. Mail automations can change only the triggering message."
                    checked={accepted ? update.variables : control.enabled}
                    disabled={
                        update.isPending || accepted || (!canOrganize && !control.enabled)
                    }
                    onChange={(enabled) => update.mutate(enabled)}
                />
                <p className="text-xs leading-5 text-primary-400">
                    {canOrganize
                        ? "Read status is shared. Agents with write access mark mail as read even when this is off. This never grants sending or permanent deletion."
                        : "Mail actions are unavailable."}
                </p>
                {update.error && <ErrorNotice error={update.error} />}
            </div>
        </Popover>
    );
}
