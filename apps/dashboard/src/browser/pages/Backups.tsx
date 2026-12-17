import { PageHeader, SectionContent } from "@homelab/ui";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { Archive } from "lucide-react";
import * as v from "valibot";

import { BackupDetails } from "../features/backups/BackupDetails";
import { BackupsPanel } from "../features/backups/BackupsPanel";
import type { BackupTarget } from "../features/backups/backupTargets";
import { useBackups } from "../features/backups/useBackups";
import { AutomationLink } from "../features/mira/AutomationLink";
import { backupLocation } from "../features/operations/inventoryLocation";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/** Open backup targets in place and keep direct links from Overview usable.
 * @returns The backup directory and the selected task or group.
 */
export function Backups() {
    const source = useBackups();
    const { backup, group } = v.parse(backupLocation, useSearch({ from: "/backups" }));
    const navigate = useNavigate({ from: "/backups" });
    const selected = source.targets.find((row) =>
        backup ? row.task?.id === backup : group && row.group?.id === group
    );
    useLinkedDialogFocus(selected?.key ?? backup ?? group, "backup-target");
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
                actions={<AutomationLink event="backup_failed" />}
                icon={Archive}
                title="Backups"
            />
            <SectionContent label="Backup inventory">
                <BackupsPanel source={source} onSelect={select} />
            </SectionContent>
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
