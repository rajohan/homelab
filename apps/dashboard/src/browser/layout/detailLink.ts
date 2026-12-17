import { linkOptions } from "@tanstack/react-router";
import { createContext, type MouseEvent, useContext } from "react";

import type { LogLocation } from "../features/logs/logLocation";
import type { inventorySearch } from "../features/operations/inventoryLocation";

export type Detail =
    | {
          kind:
              | "check"
              | "job"
              | "agent"
              | "restart"
              | "incident"
              | "backup"
              | "day"
              | "event";
          id: string;
      }
    | { kind: "notice"; id: string; view: "resolved" | "current" }
    | { kind: "task"; id: number }
    | { kind: "logs"; filters: LogLocation }
    | { kind: "failures"; view: "failures" | "failures24h" }
    | {
          kind: "inventory";
          section: "hosts" | "services" | "applications";
          search: ReturnType<typeof inventorySearch>;
      };

export const OpenDetail = createContext<((detail: Detail) => void) | undefined>(
    undefined
);

/** Resolve the same address for the panel's page shortcut and the original anchor.
 * @param detail - One supported record or filtered list.
 * @returns The ordinary bookmarkable dashboard destination.
 */
export function detailLocation(detail: Detail) {
    switch (detail.kind) {
        case "day": {
            return linkOptions({ to: "/calendar", search: { day: detail.id } });
        }
        case "event": {
            return linkOptions({ to: "/calendar", search: { event: detail.id } });
        }
        case "check": {
            return linkOptions({
                to: "/jobs",
                search: { history: "code", check: detail.id },
                hash: "history",
            });
        }
        case "job": {
            return linkOptions({
                to: "/jobs",
                search: { run: detail.id },
                hash: "history",
            });
        }
        case "agent": {
            return linkOptions({
                to: "/jobs",
                search: { agentRun: detail.id },
                hash: "mira-runs",
            });
        }
        case "failures": {
            return linkOptions({
                to: "/jobs",
                search: { history: detail.view },
                hash: "history",
            });
        }
        case "task": {
            return linkOptions({ to: "/tasks", search: { task: detail.id } });
        }
        case "logs": {
            return linkOptions({ to: "/logs", search: detail.filters });
        }
        case "incident": {
            return linkOptions({
                to: "/alerts",
                search: { incident: detail.id },
                hash: "incidents",
            });
        }
        case "notice": {
            return linkOptions({
                to: "/alerts",
                search: { notice: detail.id, view: detail.view },
            });
        }
        case "restart": {
            return linkOptions({
                to: "/updates",
                search: { restartBatch: detail.id },
                hash: "maintenance",
            });
        }
        case "inventory": {
            return linkOptions({
                to: "/infrastructure",
                search: detail.search,
                hash: detail.section,
            });
        }
        case "backup": {
            return linkOptions({
                to: "/backups",
                search: { backup: detail.id },
                hash: "protection",
            });
        }
    }
}

/** Offer in-place inspection while preserving browser link actions and standalone pages.
 * @returns Link props for an ordinary click, keyboard activation or modified click.
 */
export function useDetailLink() {
    const open = useContext(OpenDetail);
    return (detail: Detail) => ({
        ...detailLocation(detail),
        hashScrollIntoView: false,
        onClick(event: MouseEvent<HTMLAnchorElement>) {
            if (
                !open ||
                event.defaultPrevented ||
                event.button !== 0 ||
                event.metaKey ||
                event.ctrlKey ||
                event.altKey ||
                event.shiftKey
            )
                return;
            event.preventDefault();
            open(detail);
        },
    });
}
