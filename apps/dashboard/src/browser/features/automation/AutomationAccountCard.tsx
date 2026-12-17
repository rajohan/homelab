import type {
    AutomationAccount,
    AutomationCredential,
} from "@homelab/contracts/operations";
import { ActionGroup, Badge, Button, Timestamp } from "@homelab/ui";
import { KeyRound, Settings2, UserRoundX } from "lucide-react";

export type AutomationAction =
    | { kind: "rotate"; account: AutomationAccount }
    | { kind: "disable"; account: AutomationAccount }
    | { kind: "revoke"; account: AutomationAccount; credential: AutomationCredential };

/**
 * Show a machine account and its bounded credential inventory without bearer material.
 * @returns Account permissions, credential lifecycle details and explicit management actions.
 */
export function AutomationAccountCard({
    account,
    credentials,
    onEdit,
    onAction,
}: {
    readonly account: AutomationAccount;
    readonly credentials: readonly AutomationCredential[];
    readonly onEdit: () => void;
    readonly onAction: (action: AutomationAction) => void;
}) {
    return (
        <section className="space-y-4 p-4 sm:p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="min-w-0 font-semibold wrap-anywhere">{account.label}</h3>
                <Badge tone={account.disabledAt ? "neutral" : "positive"}>
                    {account.disabledAt ? "Disabled" : "Active"}
                </Badge>
            </div>
            <div className="flex flex-wrap gap-2">
                {account.capabilities.map((capability) => (
                    <Badge key={capability}>{capability}</Badge>
                ))}
            </div>
            <div className="divide-y divide-primary-700 rounded-lg border border-primary-700 bg-surface-panel">
                {credentials.map((credential) => (
                    <div
                        key={credential.id}
                        className="@container/credential flex flex-wrap items-center justify-between gap-3 p-3"
                    >
                        <div className="min-w-0 grow basis-64 text-sm">
                            <p className="text-xs wrap-anywhere">
                                Token ID <code>{credential.prefix}</code>
                            </p>
                            <p className="text-primary-400">
                                Created <Timestamp value={credential.createdAt} />
                            </p>
                            <p className="text-primary-400">
                                {credential.lastUsedAt ? (
                                    <>
                                        Last used{" "}
                                        <Timestamp value={credential.lastUsedAt} />
                                    </>
                                ) : (
                                    "Not used yet"
                                )}
                            </p>
                            <p className="text-primary-400">
                                {credential.expiresAt ? (
                                    <>
                                        Expires <Timestamp value={credential.expiresAt} />
                                    </>
                                ) : (
                                    "No expiry"
                                )}
                            </p>
                        </div>
                        {credential.revokedAt ? (
                            <Badge>Revoked</Badge>
                        ) : (
                            !account.disabledAt && (
                                <Button
                                    icon={KeyRound}
                                    aria-label={`Revoke token ${credential.prefix} for ${account.label}`}
                                    variant="danger"
                                    size="sm"
                                    className="w-full shrink-0 @min-[32rem]/credential:w-auto"
                                    onClick={() =>
                                        onAction({ kind: "revoke", account, credential })
                                    }
                                >
                                    Revoke token
                                </Button>
                            )
                        )}
                    </div>
                ))}
            </div>
            {!account.disabledAt && (
                <ActionGroup stretch={false}>
                    <Button
                        icon={UserRoundX}
                        aria-label={`Disable account ${account.label}`}
                        variant="danger"
                        onClick={() => onAction({ kind: "disable", account })}
                    >
                        Disable account
                    </Button>
                    <Button
                        icon={Settings2}
                        aria-label={`Edit permissions for ${account.label}`}
                        variant="secondary"
                        onClick={onEdit}
                    >
                        Edit permissions
                    </Button>
                    <Button
                        icon={KeyRound}
                        aria-label={`Create replacement token for ${account.label}`}
                        onClick={() => onAction({ kind: "rotate", account })}
                    >
                        Create replacement token
                    </Button>
                </ActionGroup>
            )}
        </section>
    );
}
