import { useEffect, useState } from "react";

/** Allow a short typing pause before reading task matches.
 * @param value - Latest query derived from the draft.
 * @returns The settled search text.
 */
export function useReferenceQuery(value: string) {
    const [settled, setSettled] = useState(value);
    useEffect(() => {
        const timer = setTimeout(() => setSettled(value), 160);
        return () => clearTimeout(timer);
    }, [value]);
    return settled;
}
