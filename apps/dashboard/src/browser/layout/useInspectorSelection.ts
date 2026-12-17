import { InspectorParent, InspectorTarget } from "@homelab/ui";
import { useContext, useLayoutEffect, useState } from "react";

const replaceSelection = "homelab:replace-inspector-selection";

/**
 * Share the layout's detail column between independent lists. Only peer
 * selections participate, so a nested detail can still return to its parent
 * and opening a job never discards an unfinished editor.
 * @returns The selected record and an action to replace or clear it.
 */
export function useInspectorSelection<T>() {
    const host = useContext(InspectorTarget);
    const target = useContext(InspectorParent) === undefined ? host : undefined;
    const [selected, setSelected] = useState<T>();
    useLayoutEffect(() => {
        if (!target || selected === undefined) return;
        const clear = () => setSelected(undefined);
        target.addEventListener(replaceSelection, clear);
        return () => target.removeEventListener(replaceSelection, clear);
    }, [selected, target]);

    function select(item: T | undefined) {
        if (item !== undefined) target?.dispatchEvent(new Event(replaceSelection));
        setSelected(item);
    }
    return [selected, select] as const;
}
