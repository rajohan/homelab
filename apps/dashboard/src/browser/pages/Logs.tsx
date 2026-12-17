import { PageHeader } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ScrollText } from "lucide-react";
import * as v from "valibot";

import { LogBrowser } from "../features/logs/LogBrowser";
import { logLocation } from "../features/logs/logLocation";
import { AskMira } from "../features/operator/AskMira";

/**
 * Read the collected logs of every host and service in one place.
 * @returns The logs workspace, with its filters kept in the address.
 */
export function Logs() {
    const location = v.parse(logLocation, useSearch({ from: "/logs" }));
    const navigate = useNavigate({ from: "/logs" });
    return (
        <div className="flex min-h-0 flex-1 flex-col">
            <PageHeader
                icon={ScrollText}
                title="Logs"
                actions={
                    <AskMira
                        subject={{
                            kind: "logs",
                            name: location.service ?? "Service logs",
                            host: location.host,
                            status: location.severity,
                            range: location.range,
                            id: location.field === "jobId" ? location.value : undefined,
                        }}
                    />
                }
            />
            <LogBrowser
                location={location}
                onChange={(change) =>
                    void navigate({
                        to: "/logs",
                        search: { ...location, ...change },
                        replace: true,
                        resetScroll: false,
                    })
                }
            />
        </div>
    );
}
