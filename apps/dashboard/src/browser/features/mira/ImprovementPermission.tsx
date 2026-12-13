import type { MiraAutomation } from "@homelab/contracts/mira";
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
    Textarea,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Check, ShieldCheck, ShieldMinus } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/**
 * Review or revoke one automation's fixed coding permission independently of its schedule.
 * @returns Shared bounded dialog with explicit scope, resource limits and the current grant state.
 */
export function ImprovementPermission({
    automation,
    onClose,
}: {
    readonly automation: MiraAutomation;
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
        });
    });
    const apply = (enabled: boolean) => {
        void save
            .mutateAsync(enabled)
            .then(onClose)
            .catch(() => {});
    };
    const active = grant?.enabled && grant.current;
    return (
        <Modal
            title="Automatic code changes"
            size="wide"
            onClose={onClose}
            dismissible={!save.isPending && !resolve.isPending}
        >
            <div className="space-y-4">
                <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{automation.title}</span>
                    <Badge tone={active ? "positive" : "neutral"}>
                        {active ? "Allowed" : "Requires permission"}
                    </Badge>
                </div>
                <p className="text-sm leading-6 text-primary-300">
                    Allow this automation to check a change on Main and open a draft PR
                    after the check passes and cleanup is confirmed. You still control
                    merge and deployment.
                </p>
                <Fieldset legend="Scope and limits">
                    <ul className="list-disc space-y-2 pl-5 text-sm leading-6 text-primary-300">
                        <li>
                            Any repository path. Changes to workflows or local actions
                            need your approval in Jobs before publication.
                        </li>
                        <li>
                            Up to {policy.maximumFiles} text files,{" "}
                            {policy.maximumFileBytes / 1024} KiB each. The edit plan must
                            fit within {policy.maximumPlanBytes / 1024} KiB.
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
                    Pausing this automation, automatic work, Main code execution or GitHub
                    stops further steps. Sandbox cleanup continues. Changes to the
                    automation or its integration settings require renewed permission.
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
                                    !blocked.canClose ||
                                    reason.trim().length < 10 ||
                                    save.isPending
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
                {(query.error ?? save.error ?? resolve.error) && (
                    <ErrorNotice error={query.error ?? save.error ?? resolve.error} />
                )}
                <ActionGroup>
                    {grant?.enabled && (
                        <Button
                            icon={ShieldMinus}
                            variant="danger"
                            busy={save.isPending && save.variables === false}
                            disabled={save.isPending || resolve.isPending}
                            onClick={() => apply(false)}
                        >
                            Revoke permission
                        </Button>
                    )}
                    {!active && (
                        <Button
                            icon={ShieldCheck}
                            busy={save.isPending && save.variables === true}
                            disabled={
                                !grant?.available || save.isPending || resolve.isPending
                            }
                            onClick={() => apply(true)}
                        >
                            {grant?.enabled ? "Renew permission" : "Allow code changes"}
                        </Button>
                    )}
                </ActionGroup>
            </div>
        </Modal>
    );
}
