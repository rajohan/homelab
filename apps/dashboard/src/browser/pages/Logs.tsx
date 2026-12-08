import { PageHeader } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ScrollText } from "lucide-react";
import * as v from "valibot";

import { LogBrowser } from "../features/logs/LogBrowser";
import { logLocation } from "../features/logs/logLocation";

/**
 * Read the collected logs of every host and service in one place.
 * @returns The logs workspace, with its selection kept in the address.
 */
export function Logs() {
    const location = v.parse(logLocation, useSearch({ from: "/logs" }));
    const navigate = useNavigate({ from: "/logs" });
    return (
        <div className="space-y-4">
            <PageHeader
                icon={ScrollText}
                title="Logs"
                description="Search the collected, redacted logs of every host and service."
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
