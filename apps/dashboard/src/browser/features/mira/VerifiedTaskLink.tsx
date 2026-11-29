import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";

import { ReferenceLink } from "./ReferenceLink";
import { taskByNumber } from "./taskByNumber";

/** Render the number as a link only after verifying an accessible task.
 * @returns The original text while unresolved or unavailable, otherwise its dashboard link.
 */
export function VerifiedTaskLink({
    number,
    children,
}: {
    number: number;
    children: ReactNode;
}) {
    const task = useQuery(taskByNumber(number));
    return task.data?.number === number && !task.isError ? (
        <ReferenceLink kind="task" value={String(number)}>
            {children}
        </ReferenceLink>
    ) : (
        <>{children}</>
    );
}
