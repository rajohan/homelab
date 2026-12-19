import { Button, Inspector, PageHeader, SectionContent } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { Archive, ListChecks } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { BackupDetails } from "../features/backups/BackupDetails";
import { BackupsPanel } from "../features/backups/BackupsPanel";
import type { BackupTarget } from "../features/backups/backupTargets";
import { RecoveryPanel } from "../features/backups/RecoveryPanel";
import { useBackups } from "../features/backups/useBackups";
import { backupLocation } from "../features/operations/inventoryLocation";
import { useInspectorRoute } from "../layout/useInspectorSelection";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/** Open backup targets in place and keep direct links from Overview usable.
 * @returns The backup directory and the selected task or group.
 */
export function Backups() {
    const source = useBackups();
    const { backup, group, recovery } = v.parse(
        backupLocation,
        useSearch({ from: "/backups" })
    );
    const navigate = useNavigate({ from: "/backups" });
    // On a direct link the two portals would otherwise mount child first,
    // leaving the recovery list in front of the requested backup.
    const [recoveryBody, setRecoveryBody] = useState<HTMLElement | null>(null);
    const selected = source.targets.find((row) =>
        backup ? row.task?.id === backup : group && row.group?.id === group
    );
    useInspectorRoute(recovery ? "recovery" : (backup ?? group), () => select());
    useLinkedDialogFocus(
        selected?.key ?? backup ?? group,
        recovery ? "recovery-target" : "backup-target"
    );
    function select(row?: BackupTarget, fromRecovery = false) {
        void navigate({
            to: "/backups",
            search: {
                ...(fromRecovery && { recovery: true as const }),
                ...(row?.task ? { backup: row.task.id } : { group: row?.group?.id }),
            },
            replace: true,
            resetScroll: false,
            hashScrollIntoView: false,
        });
    }
    const details = (backup || group) && (
        <BackupDetails
            key={backup ?? group}
            source={source}
            row={selected}
            triggerId={
                selected && !recovery ? "backup-target-" + selected.key : undefined
            }
            onClose={() => select(undefined, recovery)}
        />
    );
    return (
        <>
            <PageHeader
                actions={
                    <Button
                        id="backup-recovery"
                        icon={ListChecks}
                        size="sm"
                        aria-pressed={Boolean(recovery)}
                        variant="secondary"
                        className="aria-pressed:active-view"
                        onClick={() => select(undefined, !recovery)}
                    >
                        Recovery
                    </Button>
                }
                icon={Archive}
                title="Backups"
            />
            <SectionContent label="Backup inventory">
                <BackupsPanel source={source} onSelect={select} />
            </SectionContent>
            {recovery ? (
                <Inspector
                    title="Recovery readiness"
                    compactTitle="Recovery"
                    icon={ListChecks}
                    triggerId="backup-recovery"
                    contentRef={setRecoveryBody}
                    returnTo="backups"
                    onClose={() => select()}
                >
                    <RecoveryPanel
                        targets={source.targets}
                        onSelect={(row) => select(row, true)}
                    />
                    {recoveryBody && details}
                </Inspector>
            ) : (
                details
            )}
        </>
    );
}
