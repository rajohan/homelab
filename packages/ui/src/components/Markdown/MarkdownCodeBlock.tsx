import type { ComponentProps } from "react";
import type { ExtraProps } from "react-markdown";

import { CodeBlock } from "./CodeBlock";
import { markdownLanguage } from "./markdownLanguages";
import { SyntaxSource } from "./SyntaxSource";

/**
 * Give fenced and indented code a language label and explicit copy action.
 * @returns A bounded code surface without nested pre elements or raw HTML insertion.
 */
export function MarkdownCodeBlock({
    node,
    children,
}: ComponentProps<"pre"> & ExtraProps) {
    const code = node?.children.find(
        (child) => child.type === "element" && child.tagName === "code"
    );
    if (!code || code.type !== "element") return <pre>{children}</pre>;
    const source = code.children
        .map((child) => (child.type === "text" ? child.value : ""))
        .join("");
    const classes = code.properties.className;
    const language = Array.isArray(classes)
        ? String(
              classes.find(
                  (value) => typeof value === "string" && value.startsWith("language-")
              ) ?? ""
          )
              .slice(9)
              .toLowerCase()
        : "";
    return (
        <CodeBlock
            language={markdownLanguage(language) || "text"}
            copy={{ text: source, label: `Copy ${language || "code"} block` }}
        >
            <div
                data-source-line={node?.properties.dataSourceLine}
                className="max-h-(--code-block-height,24rem) overflow-auto overscroll-x-contain"
            >
                <SyntaxSource source={source} language={language} />
            </div>
        </CodeBlock>
    );
}
