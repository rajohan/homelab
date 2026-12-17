import type { ResourceState, ServiceMetric } from "@homelab/contracts/infrastructure";
import { Activity, Globe, RadioTower, ServerCog } from "lucide-react";

export const checkTypes = {
    probe: { label: "End-to-end probes", name: "Probe", icon: Globe },
    service: { label: "Native services", name: "System service", icon: ServerCog },
    exporter: { label: "Metrics exporters", name: "Exporter", icon: RadioTower },
    all: { label: "All check types", name: "Service check", icon: Activity },
};
export const checkOrder: Record<ResourceState, number> = {
    unhealthy: 0,
    unknown: 1,
    stopped: 2,
    healthy: 3,
};

const shortNumber = new Intl.NumberFormat("en-GB", { maximumFractionDigits: 2 });

/**
 * Convert the complete end-to-end probe time to a readable unit.
 * @param seconds - Total probe duration, including connection and protocol work.
 * @returns A duration with units that preserves sub-millisecond observations.
 */
export function probeDuration(seconds: number) {
    if (seconds >= 1) return shortNumber.format(seconds) + " s";
    if (seconds > 0 && seconds < 0.00001) return "<0.01 ms";
    return shortNumber.format(seconds * 1000) + " ms";
}

/**
 * Relate the earliest reported certificate expiry to the same inventory observation.
 * @param expiresAt - The certificate timestamp provided by the probe.
 * @param capturedAt - When this inventory was collected.
 * @returns A short label and a text description of the 14-day warning or expiry.
 */
export function certificateExpiry(expiresAt: string, capturedAt: string) {
    const day = 86_400_000;
    const remaining = Date.parse(expiresAt) - Date.parse(capturedAt);
    if (remaining <= 0)
        return {
            label: "Expired",
            description: "Certificate expired",
            tone: "text-rose-300",
        };
    const time = remaining < day ? "<1d" : Math.floor(remaining / day) + "d";
    return {
        label: "TLS " + time,
        description:
            remaining < 14 * day ? "TLS expires in " + time : "Certificate expiry",
        tone: remaining < 14 * day ? "text-amber-300" : "text-primary-300",
    };
}

/**
 * Describe the monitoring step that failed without assuming an endpoint outage.
 * @param service - One current check, with optional independent scrape and target results.
 * @returns A reason for missing data or a failed probe when one is known.
 */
export function checkReason(service: ServiceMetric) {
    if (service.kind !== "probe") return null;
    if (service.probe?.scrapeOk === false) return "Probe collection failed";
    if (service.probe?.scrapeOk === null) return "Collection status unavailable";
    if (service.state === "unknown") return "No probe result";
    if (service.state === "unhealthy" && !service.probe?.httpStatus)
        return "Probe failed";
    return null;
}

/**
 * Only expose readings that belong to a usable end-to-end result.
 * @param service - A check that may have disappeared from the inventory.
 * @param stale - Whether the complete inventory has expired.
 * @returns Fresh optional diagnostics, or null when no reading is safe to display.
 */
export function currentProbe(service: ServiceMetric | undefined, stale: boolean) {
    const probe = service?.probe;
    if (
        stale ||
        service?.kind !== "probe" ||
        service.state === "unknown" ||
        !probe?.scrapeOk
    )
        return null;
    if (
        probe.durationSeconds !== null ||
        probe.httpStatus !== null ||
        probe.certificateExpiresAt !== null
    )
        return probe;
    return null;
}
