import { createContext } from "react";
import type { Components } from "react-markdown";

export const MarkdownComponentsContext = createContext<Pick<Components, "a" | "div">>({});

/** Whether images on other sites are fetched at once or only after the reader asks. */
export const MarkdownExternalImagesContext = createContext<"ask" | "show">("show");
