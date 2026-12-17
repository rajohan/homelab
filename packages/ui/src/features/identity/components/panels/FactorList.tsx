import { Trash2 } from "lucide-react";

import { Timestamp } from "../../../../components/Inventory/Timestamp";
import { EmptyState, IconButton } from "../../../../index";
import type { AccountPanelProps } from "../../types";

/**
 * List one kind of authenticator with consistent timestamps and removal controls.
 * @returns The enrolled methods or a contextual empty state.
 */
export function FactorList({
    data,
    kind,
    onAction,
}: AccountPanelProps & { readonly kind: "webauthn" | "totp" }) {
    const last = data.factors.length === 1;
    const factors = data.factors.filter((factor) => factor.kind === kind);
    if (factors.length === 0)
        return (
            <EmptyState
                message={
                    kind === "webauthn"
                        ? "No security keys registered."
                        : "No authenticator apps registered."
                }
            />
        );
    return (
        <ul className="space-y-2">
            {factors.map((factor) => (
                <li
                    key={factor.id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary-700 bg-surface-card p-3"
                >
                    <div className="min-w-0 flex-1">
                        <p className="font-medium wrap-anywhere">{factor.label}</p>
                        <p className="mt-1 text-xs text-primary-400">
                            {factor.lastUsedAt ? (
                                <>
                                    Last used <Timestamp value={factor.lastUsedAt} />
                                </>
                            ) : (
                                "Not used yet"
                            )}
                        </p>
                        {last && (
                            <p className="mt-1 text-xs text-primary-300">
                                Add another security method before removing this one.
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
    );
}
