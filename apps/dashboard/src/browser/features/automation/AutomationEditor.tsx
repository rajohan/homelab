import { type AutomationAccount, type Capability } from "@homelab/contracts/operations";
import { capabilityDetails } from "@homelab/contracts/permissions";
import { Badge, FormField, Input, Notice } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { CapabilityPicker } from "./CapabilityPicker";
import { TokenLifetime } from "./TokenLifetime";

/** Edit an API account with the same guarded dismissal and verification as other settings.
 * @param props - Snapshot of the selected account, assignable permissions and one-time token handoff.
 * @returns A scrollable editor with an always available selection count and save action.
 */
export function AutomationEditor({
    account,
    available,
    onClose,
    onToken,
}: {
    readonly account?: AutomationAccount;
    readonly available: readonly Capability[];
    readonly onClose: () => void;
    readonly onToken: (token: string) => void;
}) {
    const [label, setLabel] = useState("");
    const [permissions, setPermissions] = useState<Capability[]>(() =>
        available.filter((grant) => account?.capabilities.includes(grant))
    );
    const [lifetime, setLifetime] = useState<number | null>(90);
    const name = label.trim();
    const missing = account?.capabilities.some(
        (code) => !available.some((grant) => grant === code)
    );
    const changed = account
        ? permissions.length !== account.capabilities.length ||
          permissions.some((grant) => !account.capabilities.includes(grant))
        : label.length > 0 || permissions.length > 0 || lifetime !== 90;
    const save = useOperation(async (_: void, signal) => {
        const capabilities = nonEmpty(permissions);
        if (account) {
            await api.automation.permissions.mutate(
                { id: account.id, version: account.version, capabilities },
                { signal }
            );
            return;
        }
        const created = await api.automation.create.mutate(
            {
                label: name,
                capabilities,
                expiresAt: lifetime === null ? null : Date.now() + lifetime * 86_400_000,
            },
            { signal }
        );
        onToken(created.token);
    });
    return (
        <RecordEditor
            kind="API account"
            editing={!!account}
            submitLabel={account ? "Save permissions" : "Create account"}
            accessory={
                <output>
                    <Badge tone="info">{permissions.length} selected</Badge>
                </output>
            }
            dirty={changed && !missing}
            invalid={
                !!missing || !changed || (!account && !name) || permissions.length === 0
            }
            pending={save.isPending}
            error={save.error}
            onClose={onClose}
            onSave={() => save.mutateAsync(undefined)}
        >
            {account ? (
                <h3 className="text-base font-semibold wrap-anywhere">{account.label}</h3>
            ) : (
                <>
                    <FormField
                        label="Account name"
                        error={label && !name ? "Account name is required." : undefined}
                    >
                        <Input
                            name="label"
                            required
                            maxLength={80}
                            placeholder="For example, Backup monitor"
                            value={label}
                            onChange={(event) => setLabel(event.target.value)}
                        />
                    </FormField>
                    <TokenLifetime value={lifetime} onChange={setLifetime} />
                </>
            )}
            <p className="text-sm leading-6 text-primary-400">
                Grant only the permissions this script or service needs. Tokens cannot
                manage their own access.
            </p>
            {missing && (
                <Notice tone="warning">
                    Some existing permissions are unavailable. Reopen the account after
                    refreshing to check its current access.
                </Notice>
            )}
            {!missing && (
                <CapabilityPicker
                    details={capabilityDetails}
                    available={available}
                    value={permissions}
                    onChange={setPermissions}
                />
            )}
        </RecordEditor>
    );
}
