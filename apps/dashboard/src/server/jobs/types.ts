import type { Capability, ResourceClass } from "@homelab/contracts/operations";
import type { TransactionSQL } from "bun";

export const manualApprovalMessage =
    "Manual approval required. The automatic installation was cancelled before making changes.";

/** A code-owned preflight decision. Handlers may only raise this before dispatching a change. */
export class JobNeedsManualReview extends Error {}

export interface JobDefinition {
    readonly admission?: "integration";
    readonly key: string;
    readonly label: string;
    readonly description: string;
    readonly resourceClass: ResourceClass;
    readonly capability: Capability;
    readonly resourceKeys: readonly string[];
    readonly timeoutMs: number;
    readonly attemptLimit: number;
    readonly retrySafe: boolean;
    readonly intervalSeconds: number | null;
    readonly validate: (input: unknown) => Record<string, unknown>;
}
export interface JobExecution {
    readonly signal: AbortSignal;
    readonly runId: string;
    readonly leaseToken: string;
    /** Publish a bounded, code-owned status message while this run owns its live claim. Never pass raw errors, credentials or provider responses. */
    readonly reportProgress: (message: string) => Promise<void>;
    /** Persist a result only while the job still owns its live claim. */
    readonly commit: (
        write: (transaction: TransactionSQL) => Promise<void>,
        queueAdmission?: boolean
    ) => Promise<boolean>;
}
export interface JobHandler {
    readonly definition: JobDefinition;
    readonly execute: (
        payload: Record<string, unknown>,
        context: JobExecution
    ) => Promise<void>;
}
export interface ClaimedJob {
    readonly id: string;
    readonly action: string;
    readonly payload: Record<string, unknown>;
    readonly attempt: number;
    readonly attempt_limit: number;
    readonly retry_safe: boolean;
    readonly timeout_ms: number;
    readonly resource_keys: string[];
    readonly lease_token: string;
}
