import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { formatDateTime, Notice } from "@homelab/ui";
import { useEffect, useState } from "react";

/**
 * Explain elapsed time and liveness without inventing a percentage or equating silence with failure.
 * @param props - Fenced run status returned by the regularly refreshed job inspector.
 * @returns Timing and the last reported phase, distinct from worker responsiveness.
 */
export function RunProgress({
    run,
}: {
    readonly run: ToolContracts["ops_jobs_detail"]["unpagedOutput"]["run"];
}) {
    const [now, setNow] = useState(Date.now);
    useEffect(() => {
        if (run.state !== "running") return;
        const timer = setInterval(() => setNow(Date.now()), 1000);
        return () => clearInterval(timer);
    }, [run.state]);
    const seconds = run.startedAt
        ? Math.max(
              0,
              Math.floor(
                  ((run.finishedAt ? Date.parse(run.finishedAt) : now) -
                      Date.parse(run.startedAt)) /
                      1000
              )
          )
        : 0;
    const failed = run.state === "failed" || run.state === "timed_out";
    const severity = run.hasWarnings ? "warning" : "neutral";
    return (
        <div className="space-y-2 text-sm wrap-anywhere" aria-label="Run progress">
            {run.cancelRequested && !run.finishedAt && (
                <Notice tone="warning">
                    Cancellation requested. Work may finish before the worker stops.
                </Notice>
            )}
            {run.finishedAt && run.message && (
                <Notice tone={failed ? "danger" : severity} urgent={false}>
                    {run.message}
                </Notice>
            )}
            {run.startedAt && (
                <p>
                    Elapsed: {Math.floor(seconds / 60)}m {seconds % 60}s
                </p>
            )}
            {["queued", "running"].includes(run.state) && (
                <p>
                    {run.message ??
                        (run.state === "queued"
                            ? "Waiting for an available slot and the required resources."
                            : "No progress message has been reported.")}
                </p>
            )}
            {run.lastProgressAt && (
                <p className="text-primary-400">
                    Last progress: {formatDateTime(run.lastProgressAt)}
                </p>
            )}
            {run.state === "running" && (
                <p className="text-primary-400">
                    {run.responding
                        ? "Worker responding. Some steps take several minutes without a new progress message."
                        : "Worker response is overdue. The operation's outcome has not yet been confirmed."}
                </p>
            )}
        </div>
    );
}
