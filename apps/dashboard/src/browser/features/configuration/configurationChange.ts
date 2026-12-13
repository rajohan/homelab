import type { ToolContracts } from "@homelab/contracts/generated/tools";

/** One change an operator can confirm for a host. */
export type ConfigurationChange = {
    readonly source: string;
    readonly checkedAt: string | null;
    readonly host: string;
    readonly catalogMatch: boolean | null;
    readonly changes?: readonly string[];
    readonly action: ToolContracts["ops_updates_configurationRequest"]["input"]["action"];
    readonly item?: string;
    /** The unit to restart is one the worker depends on, so Proxmox restarts it while jobs pause. */
    readonly proxmox?: boolean;
};

/**
 * Describe a change for its confirmation dialog.
 * @param change - The host, the action and the file, unit or account it concerns.
 * @returns The dialog title, what the change does, the confirm label and whether it is destructive.
 */
export function describeChange(change: ConfigurationChange): {
    readonly title: string;
    readonly description: string;
    readonly confirmLabel: string;
    readonly danger: boolean;
} {
    const { host, item = "" } = change;
    switch (change.action) {
        case "apply": {
            return {
                title: `Apply configuration on ${host}?`,
                description: `Writes the scripts, units and configuration of the installed release on ${host}, removes retired files and enables new units. Collectors and timers whose files change are restarted. Guarded files are not touched.`,
                confirmLabel: "Apply",
                danger: false,
            };
        }
        case "applyGuarded": {
            return {
                title: `Approve and install ${item}?`,
                description: `Installs the release's version of ${item} on ${host} after the host validates it. The current file is kept so it can be restored. Firewall, SSH, sudo and database access files take effect when their service next reads them.`,
                confirmLabel: "Approve and install",
                danger: true,
            };
        }
        case "restore": {
            return {
                title: `Restore previous ${item}?`,
                description: `Puts back the content ${item} had on ${host} before it was last installed from a release, or removes the file if it did not exist then.`,
                confirmLabel: "Restore previous",
                danger: true,
            };
        }
        case "restart": {
            return {
                title: `Restart ${item} on ${host}?`,
                description: change.proxmox
                    ? `${item} still runs with the files of an earlier release, and the worker depends on it. Jobs pause, and once running jobs have finished Proxmox restarts it and checks its health. Clients connected to it, such as those of a connection pool, are disconnected briefly. Worker activity shows the result.`
                    : `${item} still runs with the files of an earlier release. It will be unavailable briefly while it restarts, and the job fails if it is not active afterwards.`,
                confirmLabel: "Restart",
                danger: true,
            };
        }
        case "retireAccount": {
            return {
                title: `Remove account ${item} from ${host}?`,
                description: `Permanently removes the account ${item} and its home directory, including any SSH keys in it, from ${host}. This cannot be undone from the dashboard. It is refused while the account still runs a process.`,
                confirmLabel: "Remove account",
                danger: true,
            };
        }
    }
}
