import { InspectorParent, InspectorTarget } from "@homelab/ui";
import { useContext, useEffectEvent, useLayoutEffect, useState } from "react";

const replaceSelection = "homelab:replace-inspector-selection";

function usePeerTarget() {
    const host = useContext(InspectorTarget);
    return useContext(InspectorParent) === undefined ? host : undefined;
}

/** Give a bookmarked detail the same single column as locally opened records.
 * @param id - The route selection while it owns the column.
 * @param onReplace - Remove that record from the URL when another peer takes over.
 */
export function useInspectorRoute(id: string | undefined, onReplace: () => void) {
    const target = usePeerTarget();
    const clear = useEffectEvent(onReplace);
    useLayoutEffect(() => {
        if (!target || !id) return;
        target.dispatchEvent(new Event(replaceSelection));
        const release = () => clear();
        target.addEventListener(replaceSelection, release);
        return () => target.removeEventListener(replaceSelection, release);
    }, [target, id]);
}

/**
 * Share the layout's detail column between independent lists. Only peer
 * selections participate, so a nested detail can still return to its parent
 * and opening a job never discards an unfinished editor.
 * @returns The selected record and an action to replace or clear it.
 */
export function useInspectorSelection<T>() {
    const target = usePeerTarget();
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
