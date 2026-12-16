import type { ServiceMetric } from "@homelab/contracts/infrastructure";
import { formatDateTime, Timestamp } from "@homelab/ui";
import { Clock3, Globe, Shield } from "lucide-react";

import { certificateExpiry, probeDuration } from "./serviceChecks";

/**
 * Keep the inventory, detail view and certificate warning on the same measurements.
 * @param props - Probe diagnostics and the time the monitoring snapshot was captured.
 * @returns Only reported values, with the precise certificate time in the inspector.
 */
export function ProbeReadings({
    probe,
    capturedAt,
    detailed = false,
}: {
    readonly probe: NonNullable<ServiceMetric["probe"]>;
    readonly capturedAt: string;
    readonly detailed?: boolean;
}) {
    const { durationSeconds, httpStatus, certificateExpiresAt } = probe;
    const certificate = certificateExpiresAt
        ? certificateExpiry(certificateExpiresAt, capturedAt)
        : null;
    return (
        <span
            className={
                detailed
                    ? "probe-details grid gap-y-2 text-sm tabular-nums"
                    : "flex min-w-0 flex-wrap items-center gap-x-4 gap-y-2 text-xs text-primary-300 tabular-nums"
            }
        >
            {durationSeconds !== null && (
                <span data-probe="duration" className="probe-value">
                    <Clock3 size={15} aria-hidden="true" className="text-primary-400" />
                    <span className={detailed ? "text-primary-400" : "sr-only"}>
                        Duration
                    </span>
                    <span>{probeDuration(durationSeconds)}</span>
                </span>
            )}
            {httpStatus !== null && (
                <span data-probe="http" className="probe-value">
                    <Globe size={15} aria-hidden="true" className="text-primary-400" />
                    {detailed && <span className="text-primary-400">Response</span>}
                    <span>HTTP {httpStatus}</span>
                </span>
            )}
            {certificate && certificateExpiresAt && (
                <span
                    data-probe="certificate"
                    className="probe-value"
                    title={formatDateTime(certificateExpiresAt)}
                >
                    <Shield size={15} aria-hidden="true" className={certificate.tone} />
                    <span className={detailed ? "text-primary-400" : "sr-only"}>
                        {detailed ? certificate.description : "Certificate expiry"}
                    </span>
                    {detailed ? (
                        <Timestamp
                            className={certificate.tone}
                            value={certificateExpiresAt}
                        />
                    ) : (
                        <span className={certificate.tone}>{certificate.label}</span>
                    )}
                </span>
            )}
        </span>
    );
}
