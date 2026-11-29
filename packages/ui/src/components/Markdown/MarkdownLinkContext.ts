import { createContext, type ReactNode } from "react";
import type { Components } from "react-markdown";

export const MarkdownLinkContext = createContext<Components["a"]>("a");

export const MarkdownEditorPluginContext = createContext<ReactNode>(null);
