import { describeFile, formatJsonPreview } from "@homelab/contracts/files";
import { CodeXml, Eye } from "lucide-react";
import { useState } from "react";

import { CopyTextButton } from "../Button/CopyTextButton";
import { ChoiceBar } from "../Select/ChoiceBar";
import { CodeBlock } from "./CodeBlock";
import { Markdown } from "./Markdown";
import { SyntaxSource } from "./SyntaxSource";

function previewText(text: string, json: boolean): string {
    if (!json) return text;
    try {
        return formatJsonPreview(text);
    } catch {
        return text;
    }
}

/**
 * Render passive file text using the same Markdown and syntax components as Chat.
 * A file is not text the operator typed here: it may come from an assistant or another site,
 * so an image on another site is fetched only after the reader asks for it.
 * @returns A bounded formatted preview, source toggle for Markdown and explicit copy action.
 */
export function TextFilePreview({
    name,
    mediaType,
    text,
    truncated = false,
    section = false,
    hideFrontMatter = false,
}: {
    readonly name: string;
    readonly mediaType: string;
    readonly text: string;
    readonly truncated?: boolean;
    /** The caller already paged the original source. Preserve the entire section. */
    readonly section?: boolean;
    /** Omit leading skill metadata from rendered Markdown only. */
    readonly hideFrontMatter?: boolean;
}) {
    const [mode, setMode] = useState<"preview" | "source">("preview");
    const presentation = describeFile({ name, mediaType });
    const formatted = section ? text : previewText(text, presentation.kind === "json");
    const content = section ? formatted : formatted.slice(0, 32_000);
    const markdown = presentation.kind === "markdown";
    const rendered =
        markdown && hideFrontMatter
            ? content
                  .replace(/^---\r?\nname:[^\n]*\n[\s\S]*?\n---\r?\n/, "")
                  .trimStart() || content
            : content;
    const shortened = truncated || content.length < formatted.length;
    if (!content)
        return (
            <p className="text-sm text-primary-400">
                No readable text was found in this file.
            </p>
        );
    const copy = { text: content, label: "Copy preview" };
    const source = (
        <SyntaxSource wrap source={content} language={presentation.language} />
    );
    return (
        <div className="min-w-0 space-y-2">
            {presentation.kind === "code" || presentation.kind === "json" ? (
                <CodeBlock language={presentation.label} copy={copy}>
                    {source}
                </CodeBlock>
            ) : (
                <>
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        {markdown ? (
                            <ChoiceBar
                                label="Markdown view"
                                value={mode}
                                options={[
                                    { value: "preview", label: "Preview", icon: Eye },
                                    { value: "source", label: "Source", icon: CodeXml },
                                ]}
                                onChange={setMode}
                            />
                        ) : (
                            <span className="text-xs text-primary-400">
                                {presentation.kind === "pdf"
                                    ? "PDF text"
                                    : presentation.label}
                            </span>
                        )}
                        <CopyTextButton {...copy} iconOnly />
                    </div>
                    <div className="min-w-0 rounded-lg border border-primary-700 bg-surface-card">
                        {markdown && mode === "preview" ? (
                            <div className="p-4 [--code-block-height:none]">
                                <Markdown externalImages="ask">{rendered}</Markdown>
                            </div>
                        ) : (
                            source
                        )}
                    </div>
                </>
            )}
            {shortened && (
                <p className="text-sm text-primary-400">
                    This preview is shortened. Download the original for the complete
                    file.
                </p>
            )}
        </div>
    );
}
