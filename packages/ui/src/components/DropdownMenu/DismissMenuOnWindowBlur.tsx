import { useEffect } from "react";

/** Dismiss an open menu when input moves into a separate native document.
 * @returns No additional elements in the menu.
 */
export function DismissMenuOnWindowBlur({ close }: { readonly close: () => void }) {
    useEffect(() => {
        window.addEventListener("blur", close);
        return () => window.removeEventListener("blur", close);
    }, [close]);
    return null;
}
