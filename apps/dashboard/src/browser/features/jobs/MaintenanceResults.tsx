import type { MaintenanceResult } from "@homelab/contracts/maintenance";
import { DetailSection } from "@homelab/ui";
import { BadgeCheck } from "lucide-react";

/**
 * Present verified per-target receipts, including partial success in a failed host batch.
 * @param props - Safe results committed under the live job lease.
 * @returns Version, health, remaining restart requirements and recorded warnings.
 */
export function MaintenanceResults({
    results,
    succeeded,
}: {
    readonly succeeded: boolean;
    readonly results: readonly MaintenanceResult[];
}) {
    if (results.length === 0) return null;
    return (
        <DetailSection icon={BadgeCheck} title="Recorded results">
            {!succeeded &&
                results.some((item) => item.operation !== "restart-not-started") && (
                    <p className="text-sm text-primary-400">
                        A failed or cancelled run can leave other changes unverified.
                        Check its last progress before retrying.
                    </p>
                )}
            {results.map((result, index) => (
                <div
                    key={`${index}:${result.label}`}
                    className="space-y-1 border-b border-primary-700 pb-2 text-sm wrap-anywhere"
                >
                    <p className="font-medium">{result.label}</p>
                    {result.installed && (
                        <p className="wrap-anywhere">Installed: {result.installed}</p>
                    )}
                    {result.operation === "restart-not-started" ? (
                        <p>Restart did not start.</p>
                    ) : (
                        result.operation !== "version-check" &&
                        result.operation !== "restart-check" && (
                            <>
                                <p>Health: {healthLabels[result.health]}</p>
                                <p>Host restart: {restartLabel(result.rebootRequired)}</p>
                            </>
                        )
                    )}
                    {result.warnings.map((warning) => (
                        <p key={warning} className="text-amber-300">
                            {warning}
                        </p>
                    ))}
                </div>
            ))}
        </DetailSection>
    );
}

const healthLabels = {
    passed: "Passed",
    "preserved-stopped": "Left stopped as before",
    "not-checked": "Not checked",
};
function restartLabel(required: boolean | null): string {
    if (required === null) return "Unknown";
    return required ? "Still required" : "Not required";
}
