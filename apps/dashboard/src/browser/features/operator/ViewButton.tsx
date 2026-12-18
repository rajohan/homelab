import { Popover } from "@homelab/ui";
import { Bookmark } from "lucide-react";
import { useState } from "react";

import {
    currentView,
    type ListControls,
    sameView,
    type SavedView,
    type ViewSettings,
} from "./savedViews";
import { ViewPicker } from "./ViewPicker";

/** Open a native popover on demand. Closed directories never poll for bookmarks.
 * @param controls - Search, order and validated filter choices in one list.
 * @returns An accessible trigger that keeps the directory mounted.
 */
export function ViewButton(controls: ListControls) {
    const label = controls.section.replaceAll(/([A-Z])/gu, " $1").toLowerCase();
    // Keep one return point while switching views. It belongs to this list, not
    // the popover (which unmounts on close) or the persisted set of bookmarks.
    const [selection, setSelection] = useState<{
        section: ListControls["section"];
        view: SavedView;
        previous: ViewSettings;
    }>();
    const applied =
        selection?.section === controls.section &&
        sameView(currentView(controls), selection.view)
            ? selection
            : undefined;
    return (
        <Popover
            focus
            label={
                "Saved views for " + label + (applied ? " · " + applied.view.name : "")
            }
            trigger={
                <Bookmark
                    size={17}
                    aria-hidden="true"
                    className={applied ? "fill-accent-400/20 text-accent-300" : undefined}
                />
            }
            triggerClassName={`size-11 rounded-xl border-[6px] border-transparent bg-clip-padding text-primary-400 aria-expanded:bg-accent-400/15 aria-expanded:text-accent-300 ${controls.onSearch ? "" : "@max-[20rem]/inventory-tools:-me-2"}`}
            layout="inset"
            panelClassName="p-0 sm:p-0"
        >
            {({ close }) => (
                <ViewPicker
                    key={controls.section}
                    controls={controls}
                    selected={applied?.view.name}
                    previous={applied?.previous}
                    onSelect={(view) =>
                        setSelection(
                            view && {
                                section: controls.section,
                                view,
                                previous: applied?.previous ?? currentView(controls),
                            }
                        )
                    }
                    onClose={close}
                />
            )}
        </Popover>
    );
}
