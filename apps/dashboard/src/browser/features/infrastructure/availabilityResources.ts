import type {
    AvailabilityKind,
    InfrastructureInventory,
} from "@homelab/contracts/infrastructure";
import {
    Box,
    Boxes,
    Database,
    FolderTree,
    HardDrive,
    type LucideIcon,
    Network,
    Server,
} from "lucide-react";

import { resourceLabel } from "../operations/resourceLabel";
import { checkTypes } from "./serviceChecks";

export interface AvailabilityResource {
    readonly key: string;
    readonly id: string;
    readonly category: string;
    readonly kind: AvailabilityKind;
    readonly label: string;
    readonly group: string;
    readonly icon: LucideIcon;
}

/**
 * List the ten monitored resource categories without starting any history requests.
 * @param inventory - Current inventory identities, grouped by host and project where available.
 * @returns Selectable targets with stable kind-scoped keys and readable names.
 */
export function availabilityResources(inventory: InfrastructureInventory) {
    const result: AvailabilityResource[] = [];
    function add(
        kind: AvailabilityKind,
        category: string,
        icon: LucideIcon,
        id: string,
        label: string,
        group = ""
    ) {
        result.push({
            kind,
            category,
            icon,
            id,
            key: JSON.stringify([kind, id]),
            label,
            group,
        });
    }
    for (const host of inventory.hosts) {
        const guest = host.kind === "vm" || host.kind === "container";
        add(
            "host",
            guest ? "Guests" : "Physical hosts",
            guest ? Box : Server,
            host.id,
            resourceLabel(host.name),
            guest ? resourceLabel(host.node) : ""
        );
    }
    for (const app of inventory.applications)
        add(
            "application",
            "Applications",
            Boxes,
            app.id,
            resourceLabel(app.name),
            [resourceLabel(app.host), resourceLabel(app.project)]
                .filter(Boolean)
                .join(" · ")
        );
    for (const check of inventory.services) {
        const type = checkTypes[check.kind];
        add(
            "service",
            type.label,
            type.icon,
            check.id,
            resourceLabel(check.name),
            resourceLabel(check.host)
        );
    }
    for (const pool of inventory.storage)
        add(
            "storage",
            "Storage pools",
            Database,
            pool.id,
            resourceLabel(pool.name),
            resourceLabel(pool.node)
        );
    for (const disk of inventory.diskHealth)
        add(
            "diskHealth",
            "Physical disks",
            HardDrive,
            disk.id,
            disk.device,
            resourceLabel(disk.host)
        );
    for (const network of inventory.networks)
        add(
            "network",
            "Network interfaces",
            Network,
            network.id,
            network.device,
            resourceLabel(network.host)
        );
    for (const fs of inventory.filesystems)
        add(
            "filesystem",
            "Filesystems",
            FolderTree,
            fs.id,
            fs.mount + " · " + fs.device,
            resourceLabel(fs.host)
        );
    const order = [
        "Physical hosts",
        "Guests",
        "Applications",
        checkTypes.probe.label,
        checkTypes.service.label,
        checkTypes.exporter.label,
        "Storage pools",
        "Physical disks",
        "Network interfaces",
        "Filesystems",
    ];
    return result.toSorted(
        (a, b) =>
            order.indexOf(a.category) - order.indexOf(b.category) ||
            a.group.localeCompare(b.group) ||
            a.label.localeCompare(b.label)
    );
}
