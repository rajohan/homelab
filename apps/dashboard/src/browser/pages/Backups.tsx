import { Button, PageHeader, SectionContent } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { Archive, ListChecks } from "lucide-react";
import { Activity, useState } from "react";
import * as v from "valibot";

import { BackupDetails } from "../features/backups/BackupDetails";
import { BackupsPanel } from "../features/backups/BackupsPanel";
import type { BackupTarget } from "../features/backups/backupTargets";
import { RecoveryPanel } from "../features/backups/RecoveryPanel";
import { useBackups } from "../features/backups/useBackups";
import { AutomationLink } from "../features/mira/AutomationLink";
import { backupLocation } from "../features/operations/inventoryLocation";
import { useInspectorRoute } from "../layout/useInspectorSelection";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/** Open backup targets in place and keep direct links from Overview usable.
 * @returns The backup directory and the selected task or group.
 */
export function Backups() {
    const source = useBackups();
    const [recovery, setRecovery] = useState(false);
    const { backup, group } = v.parse(backupLocation, useSearch({ from: "/backups" }));
    const navigate = useNavigate({ from: "/backups" });
    const selected = source.targets.find((row) =>
        backup ? row.task?.id === backup : group && row.group?.id === group
    );
    useInspectorRoute(backup ?? group, () => select());
    useLinkedDialogFocus(
        selected?.key ?? backup ?? group,
        recovery ? "recovery-target" : "backup-target"
    );
    function select(row?: BackupTarget) {
        void navigate({
            to: "/backups",
            search: row?.task ? { backup: row.task.id } : { group: row?.group?.id },
            replace: true,
            resetScroll: false,
            hashScrollIntoView: false,
        });
    }
    return (
        <>
            <PageHeader
                actions={
                    <div className="flex flex-wrap items-center justify-end gap-2">
                        <Button
                            icon={ListChecks}
                            size="sm"
                            aria-pressed={recovery}
                            variant={recovery ? "primary" : "secondary"}
                            onClick={() => setRecovery(!recovery)}
                        >
                            Recovery
                        </Button>
                        <AutomationLink event="backup_failed" />
                    </div>
                }
                icon={Archive}
                title="Backups"
            />
            <Activity mode={recovery ? "hidden" : "visible"}>
                <SectionContent label="Backup inventory">
                    <BackupsPanel source={source} onSelect={select} />
                </SectionContent>
            </Activity>
            {recovery && (
                <SectionContent label="Recovery readiness">
                    <RecoveryPanel targets={source.targets} onSelect={select} />
                </SectionContent>
            )}
            {(backup || group) && (
                <BackupDetails
                    key={backup ?? group}
                    source={source}
                    row={selected}
                    onClose={() => select()}
                />
            )}
        </>
    );
}
