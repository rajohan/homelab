import type { ToolContracts } from "@homelab/contracts/generated/tools";
import type { AutomationAccount, Capability } from "@homelab/contracts/operations";
import { DetailFacts, FieldsForm, Modal } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { nonEmpty } from "../../api/nonEmpty";
import { useOperation } from "../operations/useOperation";
import { CapabilityPicker } from "./CapabilityPicker";
import { TokenLifetime } from "./TokenLifetime";

/**
 * Create a scoped machine account or edit its permissions using the shared form controls.
 * @returns A cancellation-safe editor with one-time token delivery to its owner.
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
    const [permissions, setPermissions] = useState<Capability[]>(() =>
        available.filter((grant) => account?.capabilities.includes(grant))
    );
    const [lifetime, setLifetime] = useState<number | null>(90);
    const create = useOperation(
        (input: ToolContracts["automation_create"]["input"], signal) =>
            api.automation.create.mutate(input, { signal })
    );
    const update = useOperation(
        (input: ToolContracts["automation_permissions"]["input"], signal) =>
            api.automation.permissions.mutate(input, { signal })
    );
    return (
        <Modal
            title={account ? "Edit automation permissions" : "Create automation account"}
            description="Grant only the permissions this script or service needs. Tokens cannot manage their own access."
            onClose={onClose}
            dismissible={!create.isPending && !update.isPending}
        >
            <FieldsForm
                fields={
                    account
                        ? []
                        : [
                              {
                                  name: "label",
                                  label: "Account name",
                                  placeholder: "For example, Backup monitor",
                                  maximum: 80,
                              },
                          ]
                }
                submitLabel={account ? "Save permissions" : "Create account"}
                onCancel={onClose}
                isSubmitDisabled={() => permissions.length === 0}
                onSubmit={async (values) => {
                    if (account) {
                        await update.mutateAsync({
                            id: account.id,
                            version: account.version,
                            capabilities: nonEmpty(permissions),
                        });
                        onClose();
                    } else {
                        const result = await create.mutateAsync({
                            label: values.label ?? "",
                            capabilities: nonEmpty(permissions),
                            expiresAt:
                                lifetime === null
                                    ? null
                                    : Date.now() + lifetime * 86_400_000,
                        });
                        onToken(result.token);
                    }
                }}
            >
                <div className="flex flex-col gap-6">
                    {account && (
                        <DetailFacts
                            items={[{ label: "Account", value: account.label }]}
                        />
                    )}
                    <CapabilityPicker
                        available={available}
                        value={permissions}
                        onChange={setPermissions}
                    />
                    {!account && (
                        <TokenLifetime value={lifetime} onChange={setLifetime} />
                    )}
                </div>
            </FieldsForm>
        </Modal>
    );
}
