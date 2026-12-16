import { Fingerprint, Plus, Smartphone, Trash2 } from "lucide-react";

import {
    Button,
    EmptyState,
    IconButton,
    SectionPanel,
    SuccessNotice,
    Timestamp,
} from "../../../../index";
import type { AccountPanelProps } from "../../types";

const methods = {
    webauthn: {
        id: "account-keys",
        icon: Fingerprint,
        title: "Security keys",
        add: "Add security key",
        description: "Keep a spare key in a separate place.",
        empty: "No security keys registered.",
    },
    totp: {
        id: "account-authenticators",
        icon: Smartphone,
        title: "Authenticator apps",
        add: "Add authenticator app",
        description: "Use a six-digit code from your app.",
        empty: "No authenticator apps registered.",
    },
};

/** Show the same enrolled methods in account settings and during initial setup.
 * @param props - Method kind, all factors on the account and the shared action handler.
 * @returns The registration action and removable methods, keeping the last factor protected.
 */
export function SecurityMethodPanel({
    kind,
    data,
    onAction,
    notice,
}: AccountPanelProps & { readonly kind: keyof typeof methods }) {
    const { id, title, icon, add, description, empty } = methods[kind];
    const factors = data.factors.filter((factor) => factor.kind === kind);
    const last = data.factors.length === 1;
    return (
        <SectionPanel
            id={id}
            icon={icon}
            title={title}
            description={description}
            actions={
                <Button
                    icon={Plus}
                    size="sm"
                    aria-label={add}
                    onClick={() => onAction(kind)}
                >
                    Add
                </Button>
            }
        >
            {factors.length === 0 ? (
                <EmptyState icon={icon} message={empty} />
            ) : (
                <ul className="divide-y divide-primary-700">
                    {factors.map((factor) => (
                        <li
                            key={factor.id}
                            className="flex min-w-0 items-start gap-3 py-3 first:pt-0 last:pb-0"
                        >
                            <div className="min-w-0 flex-1 space-y-1 text-xs wrap-anywhere text-primary-400">
                                <p className="text-sm font-medium text-primary-100">
                                    {factor.label}
                                </p>
                                <p>
                                    Added <Timestamp value={factor.createdAt} />
                                </p>
                                <p>
                                    {factor.lastUsedAt ? (
                                        <>
                                            Last used{" "}
                                            <Timestamp value={factor.lastUsedAt} />
                                        </>
                                    ) : (
                                        "Not used yet"
                                    )}
                                </p>
                                {last && (
                                    <p className="pt-1 text-primary-300">
                                        Add another security method before removing this
                                        one.
                                    </p>
                                )}
                            </div>
                            <IconButton
                                disabled={last}
                                size="sm"
                                variant="danger"
                                icon={Trash2}
                                label={`Remove ${factor.label}`}
                                onClick={() =>
                                    onAction({
                                        kind: "remove",
                                        factorKind: kind,
                                        id: factor.id,
                                        label: factor.label,
                                    })
                                }
                            />
                        </li>
                    ))}
                </ul>
            )}
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
        </SectionPanel>
    );
}
