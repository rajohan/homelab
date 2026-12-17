import { createContext } from "react";

/** Share the panel's sort position with the list that supplies its ordering choices. */
export const ListSortTarget = createContext<HTMLDivElement | null>(null);
