import { createContext, type ReactNode } from "react";

/** The application layout reserves a column here for the active record. */
export const InspectorTarget = createContext<HTMLElement | null | undefined>(undefined);

/** Wrap each record in its own application-provided navigation scope. */
export const InspectorScope = createContext<(children: ReactNode) => ReactNode>(
    (children) => children
);
export const InspectorParent = createContext<string | undefined>(undefined);
export const InspectorPage = createContext<ReactNode>(null);
