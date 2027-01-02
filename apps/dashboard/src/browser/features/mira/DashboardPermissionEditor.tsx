import type { MiraDashboardProfile } from "@homelab/contracts/mira";
import type { Capability } from "@homelab/contracts/permissions";
import { Badge, Notice, Switch } from "@homelab/ui";
import { useState } from "react";

import { api } from "../../api/client";
import { CapabilityPicker } from "../automation/CapabilityPicker";
import { RecordEditor } from "../operations/RecordEditor";
import { useOperation } from "../operations/useOperation";
import { dashboardPermissions, knownPermission } from "./dashboardPermissions";

/** Edit a snapshot so a background refresh cannot replace the operator's draft.
 * @param props - Dashboard binding when the editor opened and the dismissal callback.
 * @returns A guarded editor for Mira's separate operational permissions.
 */
export function DashboardPermissionEditor({
    profile,
    onClose,
}: {
    readonly profile: MiraDashboardProfile;
    readonly onClose: () => void;
}) {
    const separate = profile.version > 0;
    const initial = !separate || profile.enabled;
    const [enabled, setEnabled] = useState(initial);
    const [permissions, setPermissions] = useState<Capability[]>(() =>
        profile.capabilities.filter(knownPermission)
    );
    const available = profile.available.filter(knownPermission);
    const missing = profile.capabilities.some(
        (name) => !available.some((grant) => grant === name)
    );
    const changed =
        enabled !== initial ||
        permissions.length !== profile.capabilities.length ||
        permissions.some((grant) => !profile.capabilities.includes(grant));
    const save = useOperation((_: void, signal) =>
        api.mira.agents.saveDashboard.mutate(
            {
                revision: profile.revision,
                enabled,
                capabilities: permissions,
            },
            { signal }
        )
    );
    return (
        <RecordEditor
            kind="Mira access"
            title={separate ? "Edit Mira access" : "Set up Mira access"}
            editing={separate}
            submitLabel={separate ? "Save permissions" : "Use separate access"}
            accessory={
                <output>
                    <Badge tone="info">{permissions.length} selected</Badge>
                </output>
            }
            dirty={changed && !missing}
            invalid={
                missing ||
                (separate && !changed) ||
                (enabled && (permissions.length === 0 || !profile.ready))
            }
            pending={save.isPending}
            error={save.error}
            onClose={onClose}
            onSave={() => save.mutateAsync(undefined)}
        >
            {missing && (
                <Notice tone="warning">
                    Some permissions are unavailable. Reload before editing.
                </Notice>
            )}
            <Switch label="Dashboard access" checked={enabled} onChange={setEnabled} />
            <CapabilityPicker
                available={available}
                value={permissions}
                details={dashboardPermissions}
                onChange={setPermissions}
            />
        </RecordEditor>
    );
}
