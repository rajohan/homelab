import {
    updateChange,
    type UpdateControl,
    type UpdateItem,
    type UpdateReport,
} from "@homelab/contracts/updates";

import type { UpdateTarget } from "./configuration";
import { updateTargetRevision } from "./configuration";
import { staleUpdateReport } from "./inventory";

/**
 * Identify one automatic candidate across inventory refreshes and software views.
 * @param target - Deployment-owned installation recipe.
 * @param item - Observed package or artifact with its exact candidate identity.
 * @returns Current attempt key and its predecessor for safely reconsidered kernel plans.
 */
export function automaticUpdateKeys(target: UpdateTarget, item: UpdateItem) {
    const hash = new Bun.CryptoHasher("sha256")
        .update(
            JSON.stringify([
                updateTargetRevision(target),
                item.id,
                item.available,
                item.availableImage,
                ...(item.availableChecksum ? [item.availableChecksum] : []),
            ])
        )
        .digest("hex");
    const originalKey = `automatic-update:${target.id}:${hash}`;
    const rpiKernelPlan =
        target.driver.kind === "apt" &&
        /^apt:linux-(?:(?:base|headers|image)-rpi-(?:2712|v8)|libc-dev):arm64$/.test(
            item.id
        ) &&
        /\+rpt\d+$/.test(item.available ?? "");
    return {
        originalKey,
        key: rpiKernelPlan ? `${originalKey}:rpi-kernel-v1` : originalKey,
    };
}

/**
 * Identify production Supervisor endpoints that always install the current channel release.
 * @param target - Configured update adapter.
 * @returns Whether the operator must explicitly choose Install latest.
 */
export function requiresLatestConsent(target: UpdateTarget): boolean {
    return (
        target.driver.kind === "home-assistant" &&
        (target.driver.item === "ha:supervisor" || target.driver.item === "ha:addon:*")
    );
}

/**
 * Match software to one explicit update adapter, not merely a reporting host.
 * @param target - Deployment-owned update target.
 * @param item - Source observation being considered.
 * @returns Whether this target owns this software item.
 */
export function matchesUpdateTarget(target: UpdateTarget, item: UpdateItem): boolean {
    switch (target.driver.kind) {
        case "apt": {
            return (
                item.kind === "os" &&
                /^apt:[a-z0-9][a-z0-9+.-]*(?::[a-z0-9]+)?$/.test(item.id)
            );
        }
        case "docker": {
            return item.kind === "container" && item.name === target.driver.name;
        }
        case "home-assistant": {
            if (target.driver.item === "ha:addon:*")
                return (
                    item.kind === "application" &&
                    /^ha:addon:[a-z0-9][a-z0-9_-]{0,99}$/.test(item.id)
                );
            return (
                item.id === target.driver.item &&
                item.kind === (item.id === "ha:os" ? "os" : "application")
            );
        }
        case "native": {
            return (
                item.id === target.driver.item &&
                (item.kind === "runtime" || item.kind === "application")
            );
        }
    }
}

/**
 * Fence an update confirmation to its observed versions and configured execution target.
 * @param target - Explicit target owning the observation.
 * @param report - Source report; incomplete/stale reports cannot authorize writes.
 * @param item - Exact item retained in the source report.
 * @returns Browser-safe permission state and a confirmation revision.
 */
export function updateControl(
    target: UpdateTarget,
    report: UpdateReport & { readonly checkedAt?: string | null },
    item: UpdateItem
): UpdateControl {
    let reason: string | null = null;
    if (!matchesUpdateTarget(target, item))
        reason = "This software is not owned by the selected update target.";
    else if (staleUpdateReport(report))
        reason = "Refresh the software inventory before installing an update.";
    else if (item.held)
        reason = "This package is held. Remove the hold on its host before updating.";
    else if (target.driver.kind === "native" && item.release !== target.driver.release)
        reason =
            "The reported release provider does not match the configured update target.";
    else if (
        target.driver.kind === "docker" &&
        (item.release !== undefined || item.imageTag !== target.driver.trackingTag)
    )
        reason =
            "The reported image channel does not match the configured update target.";
    else if (
        (item.kind !== "os" || target.driver.kind === "home-assistant") &&
        (!report.checkedAt || !item.candidateVerified)
    )
        reason = "The worker must verify the available version before installation.";
    else if (item.status !== "available" || !item.available)
        reason = "No verified update is available.";
    else if (
        target.driver.kind === "home-assistant" &&
        target.driver.item.startsWith("ha:card:") &&
        !item.availableChecksum
    )
        reason = "Refresh Home Assistant to verify the official dashboard card checksum.";
    else if (
        item.kind === "container" &&
        !/@sha256:[a-f0-9]{64}$/.test(item.availableImage ?? "")
    )
        reason = "A pinned candidate image is required before updating.";
    const revision = new Bun.CryptoHasher("sha256")
        .update(
            JSON.stringify([
                updateTargetRevision(target),
                report.capturedAt,
                item.id,
                item.name,
                item.kind,
                item.installed,
                item.available,
                item.status,
                item.held,
                item.security,
                item.image,
                item.availableImage,
                item.installedVersion,
                item.availableVersion,
                item.release,
                item.imageTag,
                item.platform?.os,
                item.platform?.architecture,
                item.platform?.variant,
                ...(item.availableChecksum ? [item.availableChecksum] : []),
                ...(item.digestOnly ? ["digest-only"] : []),
            ])
        )
        .digest("hex");
    return {
        target: target.id,
        revision,
        change: updateChange(item),
        ...(requiresLatestConsent(target) ? { latestOnly: true as const } : {}),
        allowed: reason === null,
        reason,
    };
}
