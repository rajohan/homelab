import { Badge, Button, Checkbox } from "@homelab/ui";
import { ListChecks, ListX, Server } from "lucide-react";

import { type SshHost, sshHostName } from "./sshAccess";

/** Select only the hosts eligible for the proposed change.
 * @param props - Reviewed inventory, current selection and per-host exclusions.
 * @returns One accessible host list and an explicit select-all control.
 */
export function SshHostPicker({
    hosts,
    verified,
    eligible,
    selected,
    onChange,
}: {
    hosts: readonly SshHost[];
    verified: readonly string[];
    eligible: readonly string[];
    selected: readonly string[];
    onChange: (selected: string[]) => void;
}) {
    const all = selected.length === eligible.length;
    return (
        <div className="space-y-2 text-sm">
            <div className="flex items-center justify-between gap-2">
                <h3 className="inline-flex items-center gap-2 font-semibold">
                    <Server size={16} aria-hidden="true" className="text-primary-400" />
                    Hosts
                    <span className="font-normal text-primary-400 tabular-nums">
                        {selected.length} / {eligible.length}
                    </span>
                </h3>
                {eligible.length > 1 && (
                    <Button
                        size="sm"
                        variant="ghost"
                        icon={all ? ListX : ListChecks}
                        onClick={() => onChange(all ? [] : [...eligible])}
                    >
                        {all ? "Clear all" : "Select all"}
                    </Button>
                )}
            </div>
            <ul
                className="grid gap-1 rounded-lg border border-primary-700 bg-surface-card p-1 @min-[25rem]/ssh:grid-cols-2"
                aria-label="SSH hosts"
            >
                {hosts.map(({ alias }) => {
                    const name = sshHostName(alias);
                    return (
                        <li key={alias} className="min-w-0">
                            {eligible.includes(alias) ? (
                                <Checkbox
                                    label={name}
                                    checked={selected.includes(alias)}
                                    onChange={(checked) =>
                                        onChange(
                                            checked
                                                ? [...selected, alias]
                                                : selected.filter(
                                                      (item) => item !== alias
                                                  )
                                        )
                                    }
                                >
                                    <span className="flex min-w-0 grow flex-wrap items-center justify-between gap-x-1 gap-y-0.5 wrap-anywhere">
                                        {name}
                                        {alias === "ha" && (
                                            <Badge tone="warning">root</Badge>
                                        )}
                                    </span>
                                </Checkbox>
                            ) : (
                                <div className="flex min-h-11 flex-wrap items-center justify-between gap-1 px-2.5 py-2 text-primary-300">
                                    {name}
                                    {verified.includes(alias) ? (
                                        <Badge tone="positive">Verified</Badge>
                                    ) : (
                                        <Badge tone="neutral">Installed</Badge>
                                    )}
                                </div>
                            )}
                        </li>
                    );
                })}
            </ul>
        </div>
    );
}
