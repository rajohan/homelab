import type { MiraAutomation, MiraSwitch } from "@homelab/contracts/mira";
import type { DropdownMenuAction } from "@homelab/ui";
import { useNavigate } from "@tanstack/react-router";
import { Code2, History, Pause, Pencil, Play, Trash2 } from "lucide-react";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { useOperation } from "../operations/useOperation";
import { useEnableControl } from "./useEnableControl";

type Selection = { inspect: MiraAutomation } | { edit: MiraAutomation | "new" };
export type CodeSchedule = Pick<MiraAutomation, "id" | "title" | "schedule" | "version">;
type Confirmation =
    | { kind: "pause"; control: MiraSwitch; title: string }
    | { kind: "coding"; automation: CodeSchedule; resume?: number | null }
    | { kind: "delete"; automation: MiraAutomation };

/** Own actions above the virtual list so changing filters never loses a pending request or dialog.
 * @param onHistory - Open the run history restricted to the selected definition.
 * @returns The current inspector, confirmation and actions shared by a row and its details.
 */
export function useAutomationActions(onHistory: (item: MiraAutomation) => void) {
    const [selected, select] = useInspectorSelection<Selection>();
    const [confirm, setConfirm] = useState<Confirmation>();
    const navigate = useNavigate();
    const enable = useEnableControl();
    const remove = useOperation((item: MiraAutomation) =>
        api.mira.automations.delete.mutate({ id: item.id, version: item.version })
    );
    // Reuse the request ID on an uncertain response, even after filtering or editing.
    const requests = useRef(new Map<string, string>());
    const run = useOperation(async (item: MiraAutomation, signal) => {
        const requestId = requests.current.get(item.id) ?? crypto.randomUUID();
        requests.current.set(item.id, requestId);
        const result = await api.mira.automations.run.mutate(
            { id: item.id, version: item.version, requestId },
            { signal }
        );
        requests.current.delete(item.id);
        return result;
    });

    function actions(
        item: MiraAutomation,
        control: MiraSwitch | undefined,
        stale: boolean,
        flowChanged: boolean
    ) {
        const start = () => {
            if (run.isPending || stale || flowChanged) return;
            void run
                .mutateAsync(item)
                .then(({ conversationId }) =>
                    navigate({ to: "/mira/$conversationId", params: { conversationId } })
                )
                .catch(() => {});
        };
        const history = () => {
            select(undefined);
            onHistory(item);
        };
        const edit = () => select({ edit: item });
        const more: DropdownMenuAction[] = [];
        if (control)
            more.push({
                id: "enabled",
                label: control.enabled ? "Pause" : "Enable",
                icon: control.enabled ? Pause : Play,
                disabled: enable.isPending || stale || (!control.enabled && flowChanged),
                onSelect: () => {
                    if (control.enabled) {
                        setConfirm({ kind: "pause", control, title: item.title });
                    } else if (item.kind === "improvement") {
                        setConfirm({
                            kind: "coding",
                            automation: item,
                            resume: control.version,
                        });
                    } else {
                        enable.mutate(control);
                    }
                },
            });
        if (item.kind === "improvement")
            more.push({
                id: "coding",
                label: "Code permissions",
                icon: Code2,
                disabled: stale,
                onSelect: () => setConfirm({ kind: "coding", automation: item }),
            });
        more.push({
            id: "delete",
            label: "Delete",
            icon: Trash2,
            danger: true,
            disabled: stale,
            onSelect: () => setConfirm({ kind: "delete", automation: item }),
        });
        const canRun =
            item.schedule.kind !== "event" ||
            (item.schedule.event !== "cloudflare_changed" &&
                item.schedule.event !== "documentation_approved");
        const menu: DropdownMenuAction[] = [];
        if (canRun)
            menu.push({
                id: "run",
                label: "Run now",
                icon: Play,
                onSelect: start,
                disabled: run.isPending || stale || flowChanged,
            });
        menu.push(
            { id: "history", label: "Run history", icon: History, onSelect: history },
            { id: "edit", label: "Edit", icon: Pencil, onSelect: edit, disabled: stale },
            ...more
        );
        const error =
            (run.variables?.id === item.id && run.error) ||
            (control && enable.variables?.key === control.key && enable.error) ||
            null;
        return {
            canRun,
            start,
            history,
            edit,
            more,
            menu,
            error,
            busy: run.isPending && run.variables?.id === item.id,
            disabled: stale || run.isPending || flowChanged,
        };
    }
    return { selected, select, confirm, setConfirm, remove, actions };
}
export type ScheduleActions = ReturnType<
    ReturnType<typeof useAutomationActions>["actions"]
>;
