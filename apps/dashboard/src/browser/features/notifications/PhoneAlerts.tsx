import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { ErrorNotice, QueryStatus, Switch } from "@homelab/ui";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Smartphone } from "lucide-react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

const queryKey = ["operations", "notifications", "phone"] as const;

/**
 * Manage phone delivery independently of the inbox and this device's sound settings.
 * @returns A shared switch with feedback until both independent senders confirm.
 */
export function PhoneAlerts() {
    const client = useQueryClient();
    const query = useQuery({
        queryKey,
        queryFn: ({ signal }) => api.notifications.phone.query(undefined, { signal }),
        refetchInterval: ({ state: { data } }) =>
            data && (!data.monitor || !data.sentinel) ? 5000 : 30_000,
        retry: false,
    });
    const change = useOperation(
        async (input: ToolContracts["ops_notifications_setPhone"]["input"], signal) => {
            const result = await api.notifications.setPhone.mutate(input, { signal });
            await client.cancelQueries({ queryKey });
            client.setQueryData(queryKey, result);
            return result;
        }
    );
    const phone = query.data;
    const pending = [!phone?.monitor && "Monitor", !phone?.sentinel && "Sentinel"]
        .filter(Boolean)
        .join(" and ");
    return (
        <div className="space-y-2 border-b border-primary-700 px-4 py-3 sm:px-5">
            <QueryStatus
                query={query}
                label="Loading phone alerts…"
                source="Phone alerts"
            />
            {phone && (
                <div className="flex min-w-0 items-start gap-2 sm:gap-3">
                    <Smartphone
                        size={18}
                        aria-hidden="true"
                        className="size-5 shrink-0 p-px text-accent-300"
                    />
                    <Switch
                        className="[&_label]:font-semibold [&_label]:text-primary-50 [&>span]:-mt-0.5"
                        label="Phone alerts"
                        checked={phone.enabled}
                        disabled={change.isPending || query.isError}
                        onChange={(enabled) =>
                            change.mutate({ enabled, version: phone.version })
                        }
                        description={
                            <>
                                All alerts via Pushover.
                                <output className="block text-amber-300">
                                    {pending && `Waiting for ${pending}.`}
                                </output>
                                {phone.unifi === false && (
                                    <span className="block text-amber-300">
                                        UniFi check unavailable.
                                    </span>
                                )}
                            </>
                        }
                    />
                </div>
            )}
            {change.error && <ErrorNotice error={change.error} />}
        </div>
    );
}
