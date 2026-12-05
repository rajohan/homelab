import type { ToolContracts } from "./generated/tools";

type Inbox = ToolContracts["ops_notifications_list"];
export type NotificationRecord = Inbox["unpagedOutput"]["notifications"][number];
export type NotificationSeverity = NotificationRecord["severity"];
export type NotificationFilter = Required<Pick<Inbox["input"], "state">> &
    Pick<Inbox["input"], "severity">;
export type NotificationBulkInput =
    ToolContracts["ops_notifications_acknowledgeBatch"]["input"];
