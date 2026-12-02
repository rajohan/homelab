import { activeMaintenanceWindow } from "@homelab/mira/data/maintenanceWindow";
import type { SQL } from "bun";

import type { Transaction } from "../database/connection";
import { notifyJobOutcome } from "../notifications/jobOutcome";
import { auditOperation } from "../operations/audit";
import { fitsControlSlot } from "./capacity";
import { lockQueue } from "./queue";
import { type ClaimedJob, manualApprovalMessage } from "./types";

export const claimLeaseSeconds = 30;

async function hasQueuedUpdateCheck(
    transaction: Transaction,
    run: { id: string; action: string }
): Promise<boolean> {
    // A global or same-source read-only successor covers this retry. A scoped
    // preparation must never suppress recovery for other sources.
    if (run.action !== "updates.releases") return false;
    const [pending] = await transaction<{ id: string }[]>`
        SELECT id FROM job_runs WHERE action = 'updates.releases' AND state = 'queued'
        AND NOT cancel_requested AND id <> ${run.id}
        AND (payload->>'source' IS NULL OR payload->>'source' =
            (SELECT payload->>'source' FROM job_runs WHERE id = ${run.id})) LIMIT 1`;
    return Boolean(pending);
}

/**
 * Recover expired claims and acquire one runnable job and all of its resources atomically.
 * @param client - The dashboard database pool.
 * @param workerId - This process's unique registration ID.
 * @param actionKeys - The exact executable inventory for this worker.
 * @param controlOnly - Restrict the reserved lane to light/network work, including human requests.
 * @returns A fenced job claim, or undefined when no admissible work exists.
 */
export async function claimJob(
    client: SQL,
    workerId: string,
    actionKeys: readonly string[],
    controlOnly = false
): Promise<ClaimedJob | undefined> {
    return client.begin(async (transaction) => {
        await lockQueue(transaction);
        const [worker] = await transaction<
            { capacity: number; generalSlots: number }[]
        >`SELECT capacity, capacity - reserved_capacity AS "generalSlots" FROM workers
            WHERE id = ${workerId} AND NOT draining AND heartbeat_at > now() - interval '30 seconds' FOR UPDATE`;
        if (!worker)
            throw new Error(
                "Worker registration is not live; restart before claiming work"
            );
        const expired = await transaction<
            {
                id: string;
                action: string;
                retry_safe: boolean;
                attempt: number;
                attempt_limit: number;
                cancel_requested: boolean;
            }[]
        >`SELECT id, action, retry_safe, attempt, attempt_limit, cancel_requested FROM job_runs WHERE state = 'running' AND lease_expires_at <= now() LIMIT 100 FOR UPDATE SKIP LOCKED`;
        for (const run of expired) {
            const retryState =
                run.retry_safe &&
                run.attempt < run.attempt_limit &&
                !(await hasQueuedUpdateCheck(transaction, run))
                    ? "queued"
                    : "failed";
            const state = run.cancel_requested ? "cancelled" : retryState;
            await transaction`DELETE FROM resource_leases WHERE run_id = ${run.id}`;
            await transaction`UPDATE job_runs SET state = ${state}, worker_id = NULL, lease_token = NULL, lease_expires_at = NULL, available_at = now() + interval '5 seconds', finished_at = CASE WHEN ${state} = 'queued' THEN NULL ELSE now() END, message = 'Worker ownership expired; external outcome may be unknown.' WHERE id = ${run.id}`;
            await auditOperation(
                transaction,
                "system:recovery",
                `jobs.${state}`,
                run.id,
                "Worker ownership expired; external outcome may be unknown."
            );
            await notifyJobOutcome(transaction, run.id);
        }
        const [control] = await transaction<
            { paused: boolean }[]
        >`SELECT paused FROM worker_control WHERE id = 1`;
        if (control?.paused) return;
        const deployment = await activeMaintenanceWindow(transaction);
        if (deployment) return;
        const [run] = await transaction<(ClaimedJob & { fitsReserved: boolean })[]>`
            WITH occupancy AS (
                SELECT count(*) AS busy, count(*) FILTER (WHERE NOT ${fitsControlSlot(transaction)}) AS general
                FROM job_runs WHERE state='running' AND worker_id=${workerId}
            )
            SELECT id, action, payload, attempt, attempt_limit, retry_safe, timeout_ms, resource_keys,
                ${fitsControlSlot(transaction)} AS "fitsReserved"
            FROM job_runs, occupancy
            WHERE state='queued' AND available_at<=now() AND action=ANY(${transaction.array([...actionKeys], "TEXT")})
              AND busy<${worker.capacity}
              AND (${fitsControlSlot(transaction)} OR general<${worker.generalSlots})
              AND (NOT ${controlOnly} OR ${fitsControlSlot(transaction)} OR busy<${worker.generalSlots})
              AND NOT EXISTS (SELECT 1 FROM resource_leases WHERE key=ANY(job_runs.resource_keys))
              AND NOT EXISTS (SELECT 1 FROM job_runs active WHERE active.state='running' AND (
                    active.resource_class='exclusive' OR job_runs.resource_class='exclusive'
                    OR (active.resource_class='host-heavy' AND job_runs.resource_class='host-heavy')))
            ORDER BY priority DESC, CASE WHEN available_at<=now()-interval '2 minutes' THEN 2
                WHEN starts_with(requested_by,'human:') OR
                     (requested_by='system:updates' AND resource_class='interactive' AND starts_with(action,'maintenance.'))
                    THEN 1 ELSE 0 END DESC,id
            LIMIT 1 FOR UPDATE OF job_runs SKIP LOCKED`;
        // When a general lane is free, let it take the winning request before the reserved
        // lane can reacquire its host for another inspection. Running work keeps its lease.
        if (!run || (controlOnly && !run.fitsReserved)) return;
        const token = Bun.randomUUIDv7();
        await transaction`UPDATE job_runs SET state = 'running', attempt = attempt + 1, started_at = now(), worker_id = ${workerId}, lease_token = ${token}, lease_expires_at = now() + ${claimLeaseSeconds} * interval '1 second', message = NULL WHERE id = ${run.id}`;
        for (const key of run.resource_keys)
            await transaction`INSERT INTO resource_leases (key, run_id, lease_token) VALUES (${key}, ${run.id}, ${token})`;
        await auditOperation(transaction, `worker:${workerId}`, "jobs.started", run.id);
        return { ...run, attempt: run.attempt + 1, lease_token: token };
    });
}

/**
 * Renew a claim only while it remains live and has not been cancelled.
 * @param client - The dashboard database pool.
 * @param run - The acquired run and fence token.
 * @returns Whether execution may continue.
 */
export async function renewClaim(client: SQL, run: ClaimedJob): Promise<boolean> {
    const rows = await client<
        { id: string }[]
    >`UPDATE job_runs SET lease_expires_at = now() + ${claimLeaseSeconds} * interval '1 second' WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.lease_token} AND lease_expires_at > now() AND NOT cancel_requested RETURNING id`;
    return rows.length === 1;
}

/**
 * Commit integration results only inside the still-owned claim transaction.
 * @param client - The dashboard database pool.
 * @param run - The current job fence.
 * @param write - A bounded database-only result writer.
 * @param queueAdmission - Acquire the queue lock before the claim when admitting dependent jobs.
 * @returns False if ownership or cancellation prevents the commit.
 */
export async function commitClaim(
    client: SQL,
    run: ClaimedJob,
    write: (transaction: Transaction) => Promise<void>,
    queueAdmission = false
): Promise<boolean> {
    return client.begin(async (transaction) => {
        if (queueAdmission) await lockQueue(transaction);
        const rows = await transaction<
            { id: string }[]
        >`SELECT id FROM job_runs WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.lease_token} AND lease_expires_at > now() AND NOT cancel_requested FOR UPDATE`;
        if (rows.length !== 1) return false;
        await write(transaction);
        return true;
    });
}

/**
 * Settle a still-owned claim and release resources with an atomic audit record.
 * @param client - The dashboard database pool.
 * @param run - The acquired job and fence.
 * @param outcome - Classified execution result; private error messages are never persisted.
 * @returns Completion after settlement or a safe no-op for a stale worker.
 */
export async function settleClaim(
    client: SQL,
    run: ClaimedJob,
    outcome: "succeeded" | "failed" | "interrupted" | "timed_out" | "manual_review"
): Promise<void> {
    await client.begin(async (transaction) => {
        await lockQueue(transaction);
        const current = await transaction<
            { cancel_requested: boolean }[]
        >`SELECT cancel_requested FROM job_runs WHERE id = ${run.id} AND state = 'running' AND lease_token = ${run.lease_token} AND lease_expires_at > now() FOR UPDATE`;
        if (!current[0]) return;
        const terminalState = outcome === "timed_out" ? "timed_out" : "failed";
        let state =
            run.retry_safe &&
            run.attempt < run.attempt_limit &&
            !(await hasQueuedUpdateCheck(transaction, run))
                ? "queued"
                : terminalState;
        if (outcome === "succeeded") state = "succeeded";
        if (current[0].cancel_requested || outcome === "manual_review")
            state = "cancelled";
        const messages = {
            succeeded: null,
            interrupted: "Execution was interrupted.",
            timed_out: "Execution exceeded its time limit.",
            failed: "Execution failed; inspect the integration's health and configuration.",
            manual_review: manualApprovalMessage,
        } as const;
        const message = messages[outcome];
        await transaction`UPDATE job_runs SET state = ${state}, lease_token = NULL, lease_expires_at = NULL, worker_id = NULL, finished_at = CASE WHEN ${state} = 'queued' THEN NULL ELSE now() END, available_at = now() + ${Math.min(60, 2 ** run.attempt)} * interval '1 second', message = ${message} WHERE id = ${run.id}`;
        await transaction`DELETE FROM resource_leases WHERE run_id = ${run.id} AND lease_token = ${run.lease_token}`;
        await auditOperation(
            transaction,
            "system:worker",
            `jobs.${state}`,
            run.id,
            message
        );
        await notifyJobOutcome(transaction, run.id);
    });
}
