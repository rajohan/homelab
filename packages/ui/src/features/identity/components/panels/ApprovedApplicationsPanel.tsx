import { oidcScopeDescriptions } from "@homelab/contracts";
import { AppWindow, Check, Unlink } from "lucide-react";

import {
    EmptyState,
    IconButton,
    SectionPanel,
    SuccessNotice,
    Timestamp,
} from "../../../../index";
import type { AccountPanelProps } from "../../types";

/** Show every granted permission before opening the revocation confirmation.
 * @param props - The latest application grants and the account action dispatcher.
 * @returns Approvals with their recorded times and exact scopes.
 */
export function ApprovedApplicationsPanel({ data, onAction, notice }: AccountPanelProps) {
    return (
        <SectionPanel
            id="account-applications"
            title="Approved applications"
            icon={AppWindow}
        >
            {data.applications.length === 0 ? (
                <EmptyState icon={AppWindow} message="No applications approved." />
            ) : (
                <ul
                    aria-label="Approved applications"
                    className="divide-y divide-primary-700"
                >
                    {data.applications.map((app) => (
                        <li key={app.id} className="space-y-2 py-3 first:pt-0 last:pb-0">
                            <div className="flex min-w-0 items-start gap-3">
                                <div className="min-w-0 flex-1 space-y-1 wrap-anywhere">
                                    <p className="text-sm font-medium">{app.name}</p>
                                    <p className="text-xs text-primary-400">
                                        Approved <Timestamp value={app.approvedAt} />
                                    </p>
                                </div>
                                <IconButton
                                    size="sm"
                                    variant="danger"
                                    icon={Unlink}
                                    label={`Revoke ${app.name}`}
                                    onClick={() =>
                                        onAction({
                                            kind: "application",
                                            id: app.id,
                                            label: app.name,
                                        })
                                    }
                                />
                            </div>
                            {app.scopes.length > 0 && (
                                <ul className="space-y-1 rounded-lg bg-surface-card p-3 text-xs text-primary-300">
                                    {app.scopes.map((scope) => (
                                        <li
                                            key={scope}
                                            className="flex items-start gap-2 wrap-anywhere"
                                        >
                                            <Check
                                                aria-hidden="true"
                                                size={14}
                                                className="mt-px shrink-0 text-accent-300"
                                            />
                                            {oidcScopeDescriptions[scope] ?? scope}
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
        </SectionPanel>
    );
}
