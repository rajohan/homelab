import { createContext, type ReactNode } from "react";
import type { Components } from "react-markdown";

export const MarkdownComponentsContext = createContext<Pick<Components, "a" | "div">>({});

export const MarkdownEditorPluginContext = createContext<ReactNode>(null);
