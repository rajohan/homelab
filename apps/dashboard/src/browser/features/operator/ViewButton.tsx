import { Popover } from "@homelab/ui";
import { Bookmark } from "lucide-react";

import type { ListControls } from "./savedViews";
import { ViewPicker } from "./ViewPicker";

/** Open a native popover on demand. Closed directories never poll for bookmarks.
 * @param controls - Search, order and validated filter choices in one list.
 * @returns An accessible trigger that keeps the directory mounted.
 */
export function ViewButton(controls: ListControls) {
    const label = controls.section.replaceAll(/([A-Z])/gu, " $1").toLowerCase();
    return (
        <Popover
            focus
            label={"Saved views for " + label}
            trigger={<Bookmark size={17} aria-hidden="true" />}
            triggerClassName={`size-11 rounded-xl border-[6px] border-transparent bg-clip-padding text-primary-400 aria-expanded:bg-accent-400/15 aria-expanded:text-accent-300 ${controls.onSearch ? "" : "@max-[20rem]/inventory-tools:-me-2"}`}
            panelClassName="w-[min(20rem,calc(100vw-3.75rem))] p-0 sm:p-0"
        >
            {({ close }) => (
                <ViewPicker key={controls.section} controls={controls} onClose={close} />
            )}
        </Popover>
    );
}
