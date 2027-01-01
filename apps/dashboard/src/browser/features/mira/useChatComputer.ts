import type { MiraComputerSummary } from "@homelab/contracts/miraComputers";
import { useMutation, useQueryClient } from "@tanstack/react-query";

import { requestDesktop } from "./desktopClient";
import { computerName, useComputers } from "./useComputers";
import { stateKey, useDesktopState } from "./useDesktopState";

/** Keep the same pairing order as the server, even if a different computer comes online.
 * @param inventory - Owner's pairings in Settings order.
 * @param saved - An explicit choice, the pinned default or an empty preference.
 * @param now - Current time for checking pairing expiry.
 * @returns Available choices and the selected PC, including unavailable saved values.
 */
export function chatComputerChoice(
    inventory: readonly MiraComputerSummary[],
    saved: string | undefined,
    now: number
) {
    const computers = inventory.filter(
        (pc) =>
            pc.state === "paired" &&
            pc.platform === "win32" &&
            Date.parse(pc.expiresAt) > now
    );
    const value = saved ?? computers[0]?.id ?? "off";
    const selected = computers.find((pc) => pc.id === value);
    const missing = !selected && value !== "off";
    const options = [
        ...computers.map((pc) => ({
            value: pc.id,
            label: computerName(pc, computers) + (pc.connected ? "" : " · Offline"),
        })),
        ...(missing ? [{ value, label: "Unavailable PC", disabled: true }] : []),
        { value: "off", label: "Off" },
    ];
    return {
        value,
        selected,
        options,
        visible: computers.length > 0 || saved !== undefined,
    };
}

/** Offer local setup only for the selected pairing in the foreground Windows app.
 * @param saved - Computer preference in the current Chat settings draft.
 * @returns The field and an explicit save action for a pairing without a local grant.
 */
export function useChatComputer(saved: string | undefined) {
    const { query, fresh } = useComputers(5000);
    const desktop = useDesktopState(true);
    const queries = useQueryClient();
    const setup = useMutation({
        mutationFn: async (computer: string) => {
            const result = await requestDesktop({
                action: "chatComputer",
                computer,
                enabled: true,
            });
            if (result.computerId !== computer || !result.chatControl)
                throw new Error("Could not enable computer use on this PC.");
            return result;
        },
        onMutate: () => queries.cancelQueries({ queryKey: stateKey, exact: true }),
        onSuccess: (result) => queries.setQueryData(stateKey, result),
        retry: false,
    });
    const choice = chatComputerChoice(query.data ?? [], saved, query.dataUpdatedAt);
    const { selected } = choice;
    const local =
        desktop.isSuccess && desktop.data.computerId === selected?.id
            ? desktop.data
            : undefined;
    const canEnable =
        fresh &&
        selected?.connected &&
        selected.sharingCompatible &&
        local?.chatControl === false &&
        local.canStop;
    let hint: string | undefined;
    if (selected && !selected.connected) hint = "Connect this PC in the Windows app.";
    else if (selected?.connected && !selected.sharingCompatible)
        hint = "Update the Windows app to match the dashboard.";
    else if (canEnable)
        hint =
            "Enabling control lets Mira see all displays, click and type on this PC in direct chats.";
    else if (selected?.connected && !(local?.chatControl ?? selected.chatControl))
        hint = "Enable computer use once in the Windows app on this PC.";
    return { ...choice, hint, canEnable, setup, fresh };
}
