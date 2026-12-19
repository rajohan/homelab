import type { DeploymentPolicySummary } from "@homelab/contracts/deployment";
import { Badge, Button, ErrorNotice, Timestamp } from "@homelab/ui";
import { Pause, Play, Settings2 } from "lucide-react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { useOperation } from "../operations/useOperation";
import { DeploymentPauseDialog } from "./DeploymentPauseDialog";
import { DeploymentPolicyEditor } from "./DeploymentPolicyEditor";

/**
 * Show one target's automatic deployment policy and independent pause controls.
 * @param props - Target label and versioned policy from the deployment overview.
 * @returns Responsive actions and explicit pause or configuration-change status.
 */
export function DeploymentPolicyControl({
    label: targetLabel,
    policy,
    previewSelected = false,
}: {
    readonly label: string;
    readonly policy: DeploymentPolicySummary;
    readonly previewSelected?: boolean;
}) {
    const [dialog, setDialog] = useInspectorSelection<{
        kind: "edit" | "pause";
        policy: DeploymentPolicySummary;
    }>();
    // Keep the reviewed version and configuration for the whole edit, including step-up.
    const changed =
        dialog !== undefined &&
        (dialog.policy.version !== policy.version ||
            dialog.policy.revision !== policy.revision);
    const resume = useOperation((_input: void, signal) =>
        api.releases.deployment.pause.mutate(
            {
                target: policy.target,
                version: policy.version,
                paused: false,
                reason: null,
                until: null,
            },
            { signal }
        )
    );
    const modes = {
        manual: "Manual",
        patch: "Automatic patches",
        minor: "Automatic patch and minor",
    };
    let label = modes[policy.mode];
    if (policy.paused) label = "Paused";
    if (policy.configurationChanged) label = "Review policy";
    return (
        <div className="space-y-3 border-t border-primary-700 pt-3">
            <div className="grid items-center gap-3 @min-[40rem]/deployment:grid-cols-[minmax(0,1fr)_auto]">
                <div className="min-w-0 space-y-2">
                    <div className="flex flex-wrap items-center gap-2">
                        <span className="font-medium text-primary-200">
                            {previewSelected ? "Stable releases" : "Deployment policy"}
                        </span>
                        <Badge tone={policy.configurationChanged ? "warning" : "neutral"}>
                            {label}
                        </Badge>
                    </div>
                    {policy.configurationChanged ? (
                        <p className="text-primary-300">
                            Configuration changed. Review the policy before enabling
                            automatic deployment.
                        </p>
                    ) : (
                        policy.mode !== "manual" && (
                            <p className="text-primary-400">
                                Daily at {policy.window.start} · {policy.window.minutes}{" "}
                                minutes · {policy.timeZone}
                            </p>
                        )
                    )}
                    {policy.paused && (
                        <p className="wrap-break-word text-primary-300">
                            {policy.reason}
                            {policy.until !== null && (
                                <>
                                    {" "}
                                    · Resumes <Timestamp value={policy.until} />
                                </>
                            )}
                        </p>
                    )}
                </div>
                <div className="flex w-full flex-col gap-2 @min-[40rem]/deployment:w-auto @min-[40rem]/deployment:flex-row">
                    <Button
                        icon={Settings2}
                        variant="secondary"
                        disabled={resume.isPending}
                        onClick={() => setDialog({ kind: "edit", policy })}
                    >
                        Edit policy
                    </Button>
                    {policy.version > 0 &&
                        (policy.paused ? (
                            <Button
                                icon={Play}
                                variant="secondary"
                                busy={resume.isPending}
                                onClick={() => void resume.mutateAsync().catch(() => {})}
                            >
                                Resume deployment
                            </Button>
                        ) : (
                            policy.mode !== "manual" && (
                                <Button
                                    icon={Pause}
                                    variant="secondary"
                                    onClick={() => setDialog({ kind: "pause", policy })}
                                >
                                    Pause deployment
                                </Button>
                            )
                        ))}
                </div>
            </div>
            {resume.isError && <ErrorNotice error={resume.error} />}
            {dialog?.kind === "edit" && (
                <DeploymentPolicyEditor
                    key={dialog.policy.version + ":" + dialog.policy.revision}
                    label={targetLabel}
                    policy={dialog.policy}
                    changed={changed}
                    onClose={() => setDialog(undefined)}
                />
            )}
            {dialog?.kind === "pause" && (
                <DeploymentPauseDialog
                    label={targetLabel}
                    policy={dialog.policy}
                    changed={changed}
                    onClose={() => setDialog(undefined)}
                />
            )}
        </div>
    );
}
