import { useNavigate, useSearch } from "@tanstack/react-router";
import * as v from "valibot";

import { useLinkedDialogFocus } from "../../layout/useLinkedDialogFocus";
import { infrastructureLocation } from "../operations/inventoryLocation";

const sections = {
    host: "hosts",
    storage: "storage",
    application: "applications",
    check: "services",
} as const;

/** Use the same resource and section for a direct link and a selection in a directory.
 * @param kind - The inventory that owns the identifier.
 * @returns The active ID and actions that leave the underlying list and scroll position intact.
 */
export function useInfrastructureSelection(kind: keyof typeof sections) {
    const target = v.parse(
        infrastructureLocation,
        useSearch({ from: "/infrastructure" })
    );
    const id = target[kind];
    const section =
        (target.application && sections.application) ||
        (target.check && sections.check) ||
        (target.storage && sections.storage) ||
        (target.host && sections.host);
    const navigate = useNavigate({ from: "/infrastructure" });
    useLinkedDialogFocus(id, "inspect-" + kind);
    function select(next?: string) {
        void navigate({
            to: "/infrastructure",
            search: next ? { [kind]: next } : {},
            hash: sections[kind],
            replace: true,
            hashScrollIntoView: false,
            resetScroll: false,
        });
    }
    return { id, section, select, close: () => select() };
}
