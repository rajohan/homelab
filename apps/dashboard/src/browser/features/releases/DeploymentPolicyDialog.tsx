import type {
    DeploymentPolicyInput,
    DeploymentPolicySummary,
} from "@homelab/contracts/deployment";
import {
    FieldsForm,
    FormField,
    Input,
    Modal,
    Notice,
    Select,
    TimePicker,
} from "@homelab/ui";
import { useId, useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";

/**
 * Capture explicit automatic-update scope and a daily window using shared form controls.
 * @param props - Current versioned policy and dialog dismissal.
 * @returns A policy editor; saving retains an existing pause.
 */
export function DeploymentPolicyDialog({
    policy,
    changed,
    onClose,
}: {
    readonly policy: DeploymentPolicySummary;
    readonly changed: boolean;
    readonly onClose: () => void;
}) {
    const [mode, setMode] = useState(policy.mode);
    const [start, setStart] = useState(policy.window.start);
    const [minutes, setMinutes] = useState(String(policy.window.minutes));
    const suggestions = useId();
    const length = Number(minutes);
    const valid = Number.isInteger(length) && length >= 15 && length <= 240;
    const update = useOperation((input: DeploymentPolicyInput, signal) =>
        api.releases.deployment.policy.mutate(input, { signal })
    );
    return (
        <Modal
            title="Deployment policy"
            onClose={onClose}
            dismissible={!update.isPending}
        >
            <FieldsForm
                fields={[]}
                submitLabel="Save policy"
                onCancel={onClose}
                isSubmitDisabled={() => changed || (mode !== "manual" && !valid)}
                onSubmit={async () => {
                    await update.mutateAsync({
                        target: policy.target,
                        version: policy.version,
                        revision: policy.revision,
                        mode,
                        window: {
                            start,
                            minutes: valid ? length : policy.window.minutes,
                        },
                    });
                    onClose();
                }}
            >
                <div className="grid grid-cols-1 gap-4">
                    <FormField label="Automatic updates">
                        <Select
                            value={mode}
                            onChange={setMode}
                            disabled={update.isPending}
                            options={[
                                { value: "manual", label: "Off (manual)" },
                                { value: "patch", label: "Patches only" },
                                {
                                    value: "minor",
                                    label: "Patches and minor",
                                },
                            ]}
                        />
                    </FormField>
                    {mode !== "manual" && (
                        <>
                            <TimePicker
                                label="Daily window starts"
                                value={start}
                                onChange={setStart}
                                disabled={update.isPending}
                            />
                            <FormField
                                label="Window length in minutes"
                                error={
                                    valid
                                        ? undefined
                                        : "Enter a whole number from 15 to 240."
                                }
                            >
                                <Input
                                    type="number"
                                    min={15}
                                    max={240}
                                    step={1}
                                    list={suggestions}
                                    value={minutes}
                                    onChange={(event) => setMinutes(event.target.value)}
                                    disabled={update.isPending}
                                />
                                <datalist id={suggestions}>
                                    {[15, 30, 60, 120, 240].map((value) => (
                                        <option key={value} value={value} />
                                    ))}
                                </datalist>
                            </FormField>
                            <p className="text-sm text-primary-300">
                                Times follow the server clock ({policy.timeZone}). Active
                                work finishes before deployment. Major releases and
                                database changes require manual confirmation.
                            </p>
                        </>
                    )}
                    {policy.paused && (
                        <p className="text-sm text-primary-300">
                            Saving leaves the current pause in place.
                        </p>
                    )}
                    {changed && !update.isPending && (
                        <Notice tone="warning">
                            The deployment policy changed. Reopen it before saving.
                        </Notice>
                    )}
                </div>
            </FieldsForm>
        </Modal>
    );
}
