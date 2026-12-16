import { BackupDetails } from "./BackupDetails";
import { useBackups } from "./useBackups";

/** Open the same target from a task link outside the backup directory.
 * @param props - Opaque task ID and the originating page's return action.
 * @returns An in-place inspector without changing the page below it.
 */
export function LinkedBackup({
    id,
    onClose,
}: {
    readonly id: string;
    readonly onClose: () => void;
}) {
    const source = useBackups();
    return (
        <BackupDetails
            source={source}
            row={source.targets.find((row) => row.task?.id === id)}
            onClose={onClose}
        />
    );
}
