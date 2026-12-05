import type { ToolContracts } from "./generated/tools";

export type BackupState = NonNullable<
    ToolContracts["ops_backups_inventory"]["unpagedOutput"]["inventory"]
>["backups"][number]["state"];
export type BackupGroup = NonNullable<
    ToolContracts["ops_backups_catalog"]["unpagedOutput"]["inventory"]
>["groups"][number];
export type BackupSnapshot =
    ToolContracts["ops_backups_snapshots"]["unpagedOutput"]["snapshots"][number];
