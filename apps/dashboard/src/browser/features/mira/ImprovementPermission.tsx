import { miraImprovementPolicy as policy } from "@homelab/contracts/miraImprovement";
import {
    ActionGroup,
    Badge,
    Button,
    ErrorNotice,
    Fieldset,
    FormField,
    LoadingState,
    Modal,
    Notice,
    Textarea,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Check, Play, ShieldCheck, ShieldMinus } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import type { CodeSchedule } from "./useAutomationActions";

/**
 * Review or revoke one automation's fixed coding permission independently of its schedule.
 * @returns Shared bounded dialog with explicit scope, resource limits and the current grant state.
 */
export function ImprovementPermission({
    automation,
    resume,
    onClose,
}: {
    readonly automation: CodeSchedule;
    readonly resume?: number | null | undefined;
    readonly onClose: () => void;
}) {
    const [reason, setReason] = useState("");
    const query = useQuery({
        queryKey: ["operations", "mira", "improvement-grant", automation.id],
        queryFn: () => api.mira.improvements.grant.query({ id: automation.id }),
    });
    const grant = query.data;
    const blocked = grant?.blocked;
    const resolve = useOperation(() => {
        if (!blocked) throw new Error("No blocked attempt is available to review.");
        return api.mira.improvements.resolve.mutate({
            id: blocked.id,
            reviewed: true,
            reason,
        });
    });
    const save = useOperation((enabled: boolean) => {
        if (!grant) throw new Error("Coding permission has not loaded yet.");
        return api.mira.improvements.allow.mutate({
            automationId: automation.id,
            automationVersion: automation.version,
            version: grant.version,
            enabled,
            policyVersion: policy.version,
            ...(enabled &&
                resume && {
                    resume: {
                        version: resume,
                        requireCurrent: grant.enabled && grant.current,
                    },
                }),
        });
    });
    const apply = (enabled: boolean) => {
        void save
            .mutateAsync(enabled)
            .then(onClose)
            .catch(() => {});
    };
    const active = grant?.enabled && grant.current;
    const permissionLabel = grant?.enabled ? "Renew permission" : "Allow code changes";
    const busy = save.isPending || resolve.isPending;
    const error = query.error ?? save.error ?? resolve.error;
    const documentation =
        automation.schedule.kind === "event" &&
        automation.schedule.event === "documentation_approved";
    const ranges =
        automation.schedule.kind === "event" &&
        automation.schedule.event === "cloudflare_changed";
    const defaultPermission = ranges
        ? "Confirmed Cloudflare range changes can open a draft PR for the two Edge lists."
        : "Scheduled runs can check changes on Main and open draft PRs.";
    const defaultScope = ranges
        ? "Only confirmed Cloudflare range changes in traefik.yml and edge-sources.yml."
        : "Any repository path. Changes to workflows or local actions need your approval in Jobs before publication.";
    const ready = resume && active && grant.available && !blocked && query.isSuccess;
    if (ready) {
        return (
            <Modal
                key="ready"
                title="Enable automation"
                onClose={onClose}
                dismissible={!busy}
            >
                <div className="space-y-4">
                    <div className="space-y-2">
                        <p className="font-medium wrap-anywhere">{automation.title}</p>
                        <Notice tone="positive">
                            Code allowed. The schedule is still paused.
                        </Notice>
                    </div>
                    <p className="text-sm leading-6 text-primary-300">
                        {documentation
                            ? "Only a documentation edit you approve in Knowledge can open a draft PR."
                            : defaultPermission}{" "}
                        You control merge and deployment.
                    </p>
                    {error && <ErrorNotice error={error} />}
                    <ActionGroup>
                        <Button
                            icon={Play}
                            busy={save.isPending}
                            disabled={busy || query.isFetching}
                            onClick={() => apply(true)}
                        >
                            Enable schedule
                        </Button>
                    </ActionGroup>
                </div>
            </Modal>
        );
    }
    return (
        <Modal
            title={resume ? "Enable automation" : "Automatic code changes"}
            size="wide"
            onClose={onClose}
            dismissible={!busy}
        >
            <div className="space-y-4">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="min-w-0 font-medium wrap-anywhere">
                        {automation.title}
                    </span>
                    {grant && (
                        <Badge tone={active ? "positive" : "neutral"}>
                            {active ? "Code allowed" : "No code permission"}
                        </Badge>
                    )}
                </div>
                <p className="text-sm leading-6 text-primary-300">
                    {resume ? "Enable this schedule to" : "Allow this automation to"}{" "}
                    check changes on Main and open a draft PR after a successful check and
                    cleanup. You control merge and deployment.
                </p>
                <Fieldset legend="Scope and limits">
                    <ul className="list-disc space-y-2 pl-5 text-sm leading-6 text-primary-300">
                        <li>
                            {documentation
                                ? "Only the exact Markdown file reviewed in Knowledge. Each edit requires fresh approval."
                                : defaultScope}
                        </li>
                        <li>
                            {documentation
                                ? "One Markdown file"
                                : `Up to ${ranges ? Math.min(2, policy.maximumFiles) : policy.maximumFiles} text files`}
                            , {policy.maximumFileBytes / 1024} KiB each. The edit plan
                            must fit within {policy.maximumPlanBytes / 1024} KiB.
                        </li>
                        <li>
                            One {policy.minutesPerCheck}-minute check per run. Up to{" "}
                            {policy.attemptsPerDay} attempts per rolling 24 hours, one at
                            a time.
                        </li>
                        {grant && (
                            <li>
                                Main limits the container to {grant.cpus} CPUs and{" "}
                                {grant.memoryGib} GiB of memory, including up to{" "}
                                {grant.temporaryGib} GiB for temporary files.
                            </li>
                        )}
                        <li>
                            No production files or credentials. Failed checks and
                            uncertain provider actions are never retried automatically.
                        </li>
                    </ul>
                </Fieldset>
                <p className="text-sm leading-6 text-primary-400">
                    Pausing stops new steps. Cleanup continues. Edits require fresh
                    permission.
                </p>
                {query.isPending && <LoadingState label="Loading coding permission…" />}
                {grant && !grant.available && (
                    <p className="text-sm text-primary-300">
                        Qualified Main and GitHub integrations must be enabled before
                        allowing code changes.
                    </p>
                )}
                {grant?.enabled && !grant.current && (
                    <p className="text-sm text-primary-300">
                        The automation or integration settings changed. Review the current
                        scope before renewing permission.
                    </p>
                )}
                {blocked && (
                    <Fieldset legend="Blocked attempt">
                        <p className="text-sm text-primary-300">{blocked.reason}</p>
                        <FormField label="Review note">
                            <Textarea
                                value={reason}
                                onChange={(event) => setReason(event.target.value)}
                                rows={3}
                                maxLength={2000}
                            />
                        </FormField>
                        <ActionGroup>
                            <Button
                                icon={Check}
                                variant="secondary"
                                disabled={
                                    !blocked.canClose || reason.trim().length < 10 || busy
                                }
                                busy={resolve.isPending}
                                onClick={() => {
                                    void resolve
                                        .mutateAsync(undefined)
                                        .then(onClose)
                                        .catch(() => {});
                                }}
                            >
                                Close reviewed attempt
                            </Button>
                        </ActionGroup>
                    </Fieldset>
                )}
                {error && <ErrorNotice error={error} />}
                <ActionGroup>
                    {!resume && grant?.enabled && (
                        <Button
                            icon={ShieldMinus}
                            variant="danger"
                            busy={save.isPending && save.variables === false}
                            disabled={busy || query.isFetching}
                            onClick={() => apply(false)}
                        >
                            Revoke permission
                        </Button>
                    )}
                    {resume && (
                        <Button variant="secondary" disabled={busy} onClick={onClose}>
                            Keep paused
                        </Button>
                    )}
                    {!active && (
                        <Button
                            icon={ShieldCheck}
                            busy={save.isPending && save.variables === true}
                            disabled={
                                !grant?.available ||
                                !!blocked ||
                                busy ||
                                query.isFetching ||
                                !query.isSuccess
                            }
                            onClick={() => apply(true)}
                        >
                            {resume ? "Allow and enable" : permissionLabel}
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </Modal>
    );
}
