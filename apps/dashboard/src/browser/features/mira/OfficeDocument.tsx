import type { Content } from "@homelab/contracts/generated/http";
import { CopyTextButton, EmptyState, Select } from "@homelab/ui";
import { FileText, Presentation, Sheet } from "lucide-react";
import { useState } from "react";

import { OfficeTable } from "./OfficeTable";

type DocumentContent = Extract<Content, { sections: unknown }>;

/** Show one immutable document section without interpreting embedded links or markup.
 * @param props - Text and saved cell values returned by the document reader.
 * @returns A section selector, a copy action and the selected paragraphs and tables.
 */
export function OfficeDocument({ content }: { readonly content: DocumentContent }) {
    const { format, sections } = content;
    const [current, setCurrent] = useState("0");
    const section = sections[Number(current)] ?? sections[0];
    const sheets = format === "xlsx" || format === "ods";
    const Icon = {
        docx: FileText,
        odt: FileText,
        ods: Sheet,
        xlsx: Sheet,
        pptx: Presentation,
        odp: Presentation,
    }[format];
    const label = sheets ? "Worksheet" : "Slide";
    const blocks = section?.blocks ?? [];
    const plain = blocks
        .map((block) => {
            if ("heading" in block) return block.heading;
            if ("paragraph" in block) return block.paragraph;
            return block.table.map((row) => row.join("\t")).join("\n");
        })
        .join("\n");
    return (
        <div className="min-w-0 space-y-3">
            <div className="flex min-w-0 items-center gap-2">
                {sections.length > 1 ? (
                    <Select
                        icon={Icon}
                        label={label}
                        value={current}
                        className="min-w-0 flex-1"
                        onChange={setCurrent}
                        options={sections.map(({ title }, index) => ({
                            value: String(index),
                            label: title,
                        }))}
                    />
                ) : (
                    <span className="flex min-w-0 flex-1 items-center gap-2 text-sm text-primary-300">
                        <Icon
                            size={16}
                            className="shrink-0 text-accent-300"
                            aria-hidden="true"
                        />
                        <span className="wrap-anywhere">
                            {section?.title || format.toUpperCase()}
                        </span>
                    </span>
                )}
                {plain && <CopyTextButton text={plain} label="Copy preview" iconOnly />}
            </div>
            {content.truncated && (
                <p className="text-sm text-primary-400">
                    This preview is shortened. Download the original for the complete
                    file.
                </p>
            )}
            <div
                key={current}
                className="min-w-0 space-y-3 text-sm leading-6 wrap-anywhere text-primary-200"
            >
                {blocks.length === 0 && (
                    <EmptyState message="No readable text in this section." />
                )}
                {blocks.map((block, index) => {
                    if ("table" in block)
                        return <OfficeTable key={index} rows={block.table} />;
                    if ("heading" in block)
                        return (
                            <h3
                                key={index}
                                className="pt-1 text-base font-semibold whitespace-pre-wrap text-primary-50 first:pt-0"
                            >
                                {block.heading}
                            </h3>
                        );
                    return (
                        <p key={index} className="whitespace-pre-wrap">
                            {block.paragraph}
                        </p>
                    );
                })}
            </div>
        </div>
    );
}
