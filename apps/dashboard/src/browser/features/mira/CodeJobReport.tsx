import type { MiraCodeJob } from "@homelab/contracts/miraCodeJobs";
import { Card, SectionHeader, Timestamp } from "@homelab/ui";
import { File, ScrollText, Server } from "lucide-react";

import { ActionStatus } from "./ActionStatus";
import { codeJobCleanupLabels, codeJobPhase } from "./codeJobPresentation";
import { MessageAttachments } from "./MessageAttachments";

/** Display the same evidence in a receipt and in the operator's review.
 * @param props.job - The owned run with its inputs, output and cleanup state.
 * @returns Status and retained results without execution controls.
 */
export function CodeJobReport({ job }: { readonly job: MiraCodeJob }) {
    return (
        <>
            <Card className="@container/job space-y-4">
                <SectionHeader
                    title={job.content.title}
                    icon={Server}
                    badge={
                        <ActionStatus
                            state={job.state}
                            cleaning={job.cleanup === "pending"}
                        />
                    }
                />
                <dl className="grid gap-x-4 gap-y-2 text-sm wrap-anywhere @min-[17rem]/job:grid-cols-2 [&_dt]:mb-0.5 [&_dt]:text-xs">
                    <div>
                        <dt className="text-primary-400">Host</dt>
                        <dd>Main · local</dd>
                    </div>
                    <div>
                        <dt className="text-primary-400">Progress</dt>
                        <dd>{codeJobPhase(job)}</dd>
                    </div>
                    <div>
                        <dt className="text-primary-400">Sandbox cleanup</dt>
                        <dd>{codeJobCleanupLabels[job.cleanup]}</dd>
                    </div>
                    {job.exitCode !== null && (
                        <div>
                            <dt className="text-primary-400">Exit code</dt>
                            <dd>{job.exitCode}</dd>
                        </div>
                    )}
                    <div>
                        <dt className="text-primary-400">Created</dt>
                        <dd>
                            <Timestamp value={job.createdAt} />
                        </dd>
                    </div>
                </dl>
                {job.cancelRequested && job.cleanup === "pending" && (
                    <p className="text-sm text-primary-300">
                        Cancellation requested. Waiting for sandbox cleanup.
                    </p>
                )}
                {job.message && (
                    <p className="text-sm wrap-anywhere text-primary-300">
                        {job.message}
                    </p>
                )}
                <pre className="max-h-72 overflow-auto rounded-lg border border-primary-700 bg-surface-heading p-3 text-xs leading-relaxed wrap-anywhere whitespace-pre-wrap">
                    {job.content.command}
                </pre>
            </Card>
            {(job.content.inputs.length > 0 || job.content.outputs.length > 0) && (
                <Card className="space-y-3">
                    <SectionHeader title="Selected files" icon={File} />
                    <p className="text-sm wrap-anywhere text-primary-300">
                        Inputs:{" "}
                        {job.content.inputs.map((file) => file.name).join(", ") || "None"}
                    </p>
                    {job.content.inputs.length > 0 && (
                        <MessageAttachments
                            ids={job.content.inputs.map((file) => file.id)}
                        />
                    )}
                    <p className="text-sm wrap-anywhere text-primary-300">
                        Results: {job.content.outputs.join(", ") || "None"}
                    </p>
                    {job.files.length > 0 && (
                        <MessageAttachments ids={job.files.map((file) => file.id)} />
                    )}
                </Card>
            )}
            {(job.stdout || job.stderr || job.output) && (
                <Card className="space-y-3">
                    <SectionHeader title="Logs" icon={ScrollText} />
                    {(
                        [
                            ["Standard output", job.stdout],
                            ["Standard error", job.stderr],
                            ["Combined output", job.output],
                        ] as const
                    )
                        .filter(([, text]) => text)
                        .map(([label, text]) => (
                            <div key={label}>
                                <p className="mb-2 text-xs text-primary-400">{label}</p>
                                <pre className="max-h-72 overflow-auto rounded-lg border border-primary-700 bg-surface-heading p-3 text-xs wrap-anywhere whitespace-pre-wrap">
                                    {text}
                                </pre>
                            </div>
                        ))}
                </Card>
            )}
        </>
    );
}
