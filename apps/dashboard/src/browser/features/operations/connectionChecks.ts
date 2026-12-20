import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Activity,
    BellRing,
    Bot,
    Boxes,
    DatabaseBackup,
    FileClock,
    GitPullRequest,
    ListChecks,
    Mail,
    SquareTerminal,
} from "lucide-react";

type Check = ToolContracts["mira_integrations_check"];
export type ConnectionResult = Check["output"][number];
export type ConnectionTarget = ConnectionResult["target"];

export const connections = {
    dashboard: {
        title: "Mira access",
        icon: Bot,
        description: "Current API account and read permissions",
    },
    models: {
        title: "Models",
        icon: Boxes,
        description: "Latest provider sign-in checks",
    },
    github: {
        title: "GitHub",
        icon: GitPullRequest,
        description: "Mira’s repository role, main and open PRs",
    },
    code: {
        title: "Code host",
        icon: SquareTerminal,
        description: "Main’s heartbeat and approved configuration",
    },
    mail: {
        title: "AgentMail",
        icon: Mail,
        description: "Inbox, Trash and sender configuration",
    },
    metrics: {
        title: "Metrics",
        icon: Activity,
        description: "Host measurements in the last three minutes",
    },
    logs: {
        title: "Logs",
        icon: FileClock,
        description: "Host logs in the last five minutes",
    },
    alerts: {
        title: "Incidents",
        icon: BellRing,
        description: "Alertmanager read access",
    },
    rules: {
        title: "Rules",
        icon: ListChecks,
        description: "Monitoring rules and evaluation data",
    },
    backups: {
        title: "PBS",
        icon: DatabaseBackup,
        description: "Snapshot catalog in each configured datastore",
    },
} satisfies Record<
    ConnectionTarget,
    { title: string; icon: typeof Bot; description: string }
>;

export const allConnections = Object.keys(connections) as Check["input"]["targets"];

export const connectionStates = {
    passed: { label: "Passed", tone: "positive" },
    limited: { label: "Limited", tone: "warning" },
    failed: { label: "Failed", tone: "danger" },
    missing: { label: "Not configured", tone: "neutral" },
    paused: { label: "Paused", tone: "neutral" },
    pending: { label: "Checking", tone: "info" },
} as const;
