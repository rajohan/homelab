import type { ToolContracts } from "./generated/tools";

export type DeploymentPolicyInput =
    ToolContracts["ops_releases_deployment_policy"]["input"];
export type DeploymentPolicySummary =
    ToolContracts["ops_releases_deployment_overview"]["unpagedOutput"]["targets"][number]["policy"];

/**
 * Classify publication evidence without treating an active build as a failed release.
 * @param release - Verification result and workflow state from the release reader.
 * @returns A presentation state; only verified evidence permits deployment.
 */
export function releasePublicationState(
    release: Pick<
        NonNullable<
            ToolContracts["ops_releases_overview"]["unpagedOutput"]["release"]
        >["value"],
        "verified" | "tests"
    >
) {
    if (release.verified) return "verified";
    if (
        [
            "not_started",
            "queued",
            "in_progress",
            "waiting",
            "pending",
            "requested",
        ].includes(release.tests)
    )
        return "publishing";
    if (
        [
            "failure",
            "cancelled",
            "timed_out",
            "action_required",
            "startup_failure",
        ].includes(release.tests)
    )
        return "failed";
    return "unverified";
}
