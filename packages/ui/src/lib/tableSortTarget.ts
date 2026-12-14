import { createContext } from "react";

/** The nearest panel or dialog owns the mobile sort picker. Columns stay with the table. */
export const TableSortTarget = createContext<HTMLDivElement | null>(null);
