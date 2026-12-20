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
            triggerClassName="min-w-0 justify-start gap-2 -mx-1 px-1 text-sm"
            layout="inset"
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
            <div className="min-h-0 space-y-1 overflow-y-auto overscroll-contain px-1">
                <bdi className="block text-sm font-medium wrap-anywhere">{inboxId}</bdi>
                <Switch
                    label="Let agents organize mail"
                    className="items-center py-2"
                    checked={accepted ? update.variables : control.enabled}
                    disabled={
                        update.isPending || accepted || (!canOrganize && !control.enabled)
                    }
                    onChange={(enabled) => update.mutate(enabled)}
                />
                {!canOrganize && (
                    <p className="text-xs leading-5 text-primary-400">
                        Mail actions are unavailable.
                    </p>
                )}
                {update.error && <ErrorNotice error={update.error} />}
            </div>
        </Popover>
    );
}
