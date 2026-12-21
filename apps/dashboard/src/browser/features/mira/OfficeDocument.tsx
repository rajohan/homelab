import type { Content } from "@homelab/contracts/generated/http";
import { CopyTextButton, EmptyState, Select, Virtualizer } from "@homelab/ui";
import { FileText, Presentation, Sheet } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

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
    const body = useRef<HTMLDivElement>(null);
    // Use one virtual window for the whole section. Independent row windows in
    // adjacent tables compete to restore the same inspector scroll position.
    const spans: { block: (typeof blocks)[number]; start: number; end: number }[] = [];
    for (const block of blocks) {
        const start = spans.length;
        // Measure small tables as a single block, including borders and spacing.
        const count = "table" in block && block.table.length > 8 ? block.table.length : 1;
        const span = { block, start, end: start + count };
        for (let i = 0; i < count; i++) spans.push(span);
    }
    function render(
        from: number,
        until: number,
        measure?: (node: Element | null) => void
    ) {
        const visible: ReactNode[] = [];
        for (let index = from; index < until;) {
            const { block, start, end } = spans[index]!;
            const multiple = end - start > 1;
            let child: ReactNode;
            if ("table" in block) {
                child = (
                    <OfficeTable
                        rows={block.table}
                        offset={start}
                        first={index - start}
                        end={multiple ? Math.min(until, end) - start : block.table.length}
                        measure={multiple ? measure : undefined}
                    />
                );
            } else if ("heading" in block) {
                child = (
                    <h3
                        className={`text-base font-semibold whitespace-pre-wrap text-primary-50 ${start ? "pt-1" : ""}`}
                    >
                        {block.heading}
                    </h3>
                );
            } else {
                child = <p className="whitespace-pre-wrap">{block.paragraph}</p>;
            }
            visible.push(
                <div
                    key={start}
                    ref={multiple ? undefined : measure}
                    data-index={start}
                    className={end < spans.length ? "pb-3" : undefined}
                >
                    {child}
                </div>
            );
            index = end;
        }
        return visible;
    }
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
                className="min-w-0 text-sm leading-6 wrap-anywhere text-primary-200"
            >
                {blocks.length === 0 && (
                    <EmptyState message="No readable text in this section." />
                )}
                {spans.length > 64 ? (
                    <Virtualizer count={spans.length} listRef={body} getKey={String}>
                        {({ items, before, after, measureElement }) => (
                            <div
                                ref={body}
                                className="[overflow-anchor:none]"
                                style={{ paddingTop: before, paddingBottom: after }}
                            >
                                {render(
                                    items[0]?.index ?? 0,
                                    (items.at(-1)?.index ?? -1) + 1,
                                    measureElement
                                )}
                            </div>
                        )}
                    </Virtualizer>
                ) : (
                    render(0, spans.length)
                )}
            </div>
        </div>
    );
}
