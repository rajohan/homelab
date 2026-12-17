import { Badge, ErrorNotice, IconButton, Timestamp } from "@homelab/ui";
import { Play, RotateCw } from "lucide-react";

import {
    type ConnectionResult,
    connections,
    connectionStates,
    type ConnectionTarget,
} from "./connectionChecks";
import { useExpired } from "./useExpired";

/** Keep each result with its scope, observation time and individual retry.
 * @param props - The fixed integration and the result of the latest explicit check.
 * @returns One keyboard-operable item without a second detail view.
 */
export function ConnectionRow({
    target,
    result,
    error,
    busy,
    disabled,
    onCheck,
}: {
    readonly target: ConnectionTarget;
    readonly result: ConnectionResult | undefined;
    readonly error: Error | null;
    readonly busy: boolean;
    readonly disabled: boolean;
    readonly onCheck: () => void;
}) {
    const { title, icon: Icon, description } = connections[target];
    const stale = useExpired(Date.parse(result?.checkedAt ?? "") + 300_000);
    const state = busy
        ? connectionStates.pending
        : result &&
          (stale && result.checkedAt
              ? { label: "Stale", tone: "warning" as const }
              : connectionStates[result.state]);
    return (
        <li className="grid min-w-0 grid-cols-[1.125rem_minmax(0,1fr)_2.75rem] items-start gap-x-2 gap-y-0.5 py-2 first:pt-0 last:pb-0">
            <Icon size={18} aria-hidden="true" className="mt-3.25 text-primary-400" />
            <div className="flex min-h-11 min-w-0 flex-wrap items-center justify-between gap-x-2 gap-y-1 py-1 text-sm">
                <span className="font-medium">{title}</span>
                {state && <Badge tone={state.tone}>{state.label}</Badge>}
            </div>
            <IconButton
                icon={result ? RotateCw : Play}
                label={"Check " + title}
                disabled={disabled && !busy}
                busy={busy}
                busyLabel={"Checking " + title}
                onClick={onCheck}
            />
            <div className="col-span-2 col-start-2 min-w-0 space-y-1 pb-1 text-xs leading-5 wrap-anywhere text-primary-300">
                <p>
                    {busy && result?.state !== "pending"
                        ? description
                        : (result?.detail ?? description)}
                </p>
                {!busy && result?.checkedAt && (
                    <Timestamp className="text-primary-400" value={result.checkedAt} />
                )}
            </div>
            {error && (
                <div className="col-span-full mt-2">
                    <ErrorNotice error={error} />
                </div>
            )}
        </li>
    );
}
