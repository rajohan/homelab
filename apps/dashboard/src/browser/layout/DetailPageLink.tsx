import { Link } from "@tanstack/react-router";
import { ArrowUpRight } from "lucide-react";

import type { InventorySection } from "../features/operations/inventoryLocation";
import { type Detail, detailLocation, opensHere } from "./detailLink";

/** Open the current directory or record on its full page.
 * @param props - A bookmarkable destination and close handler for same-tab navigation.
 * @returns The shared inspector shortcut.
 */
export function DetailPageLink({
    destination,
    onClose,
}: {
    readonly destination: Detail | InventorySection;
    readonly onClose: () => void;
}) {
    const location =
        typeof destination === "string"
            ? { to: "/infrastructure" as const, hash: destination }
            : detailLocation(destination);
    return (
        <Link
            {...location}
            onClick={(event) => {
                if (opensHere(event)) onClose();
            }}
            hashScrollIntoView={false}
            title="Open full page"
            aria-label="Open full page"
            className="grid size-11 shrink-0 place-items-center rounded-lg text-primary-300 transition-colors hover:bg-primary-800 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
        >
            <ArrowUpRight size={20} aria-hidden="true" />
        </Link>
    );
}
