import { createContext } from "react";

/** The application layout reserves a column here for the active record. */
export const InspectorTarget = createContext<HTMLElement | null | undefined>(undefined);
