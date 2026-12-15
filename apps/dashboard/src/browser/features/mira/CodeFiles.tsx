import { describeFile } from "@homelab/contracts/files";
import {
    Badge,
    BreakableName,
    CopyTextButton,
    fileTypeIcon,
    SyntaxSource,
} from "@homelab/ui";

import type { api } from "../../api/client";

type FileEdit = Awaited<
    ReturnType<typeof api.mira.code.source.query>
>["plan"]["files"][number];

function fileStatus(file: FileEdit) {
    if ("splices" in file) return "Edit";
    if (file.content === null) return "Delete";
    return file.beforeSha256 === null ? "New file" : "Replace";
}

/**
 * Render checked edits and replacements as passive source text.
 * @returns Bounded themed code surfaces with explicit file operations.
 */
export function CodeFiles({ files }: { readonly files: readonly FileEdit[] }) {
    return (
        <div className="space-y-3">
            {files.map((file) => {
                const Icon = fileTypeIcon({ name: file.path });
                return (
                    <section
                        key={file.path}
                        aria-label={`Changes to ${file.path}`}
                        className="@container/code-file min-w-0 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                    >
                        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 border-b border-primary-700 bg-surface-heading px-3 py-2 @min-[24rem]/code-file:flex-nowrap">
                            <Icon
                                size={16}
                                aria-hidden="true"
                                className="shrink-0 text-primary-400"
                            />
                            <p className="order-last w-full min-w-0 font-mono text-xs leading-relaxed wrap-anywhere text-primary-200 @min-[24rem]/code-file:order-0 @min-[24rem]/code-file:flex-1">
                                <BreakableName>{file.path}</BreakableName>
                            </p>
                            <Badge
                                tone={
                                    "content" in file && file.content === null
                                        ? "warning"
                                        : "neutral"
                                }
                            >
                                {fileStatus(file)}
                            </Badge>
                            {"content" in file && file.content !== null && (
                                <CopyTextButton
                                    text={file.content}
                                    label={`Copy ${file.path}`}
                                    className="ms-auto size-8 pointer-coarse:size-11"
                                    iconOnly
                                />
                            )}
                        </div>
                        {"splices" in file && (
                            <div className="max-h-96 overflow-auto overscroll-x-contain">
                                {file.splices.map(({ start, deleteCount, insert }) => (
                                    <div key={start}>
                                        <p className="px-3 py-2 font-mono text-xs text-primary-300">
                                            Offset {start} ·{" "}
                                            {deleteCount
                                                ? `Remove ${deleteCount} UTF-16 units`
                                                : "Insert"}
                                        </p>
                                        {insert && (
                                            <SyntaxSource
                                                source={insert}
                                                language={
                                                    describeFile({ name: file.path })
                                                        .language
                                                }
                                            />
                                        )}
                                    </div>
                                ))}
                            </div>
                        )}
                        {"content" in file &&
                            (file.content === null ? (
                                <p className="p-4 text-sm text-primary-300">
                                    This file will be deleted.
                                </p>
                            ) : (
                                <div className="max-h-96 overflow-auto overscroll-x-contain">
                                    <SyntaxSource
                                        source={file.content}
                                        language={
                                            describeFile({ name: file.path }).language
                                        }
                                    />
                                </div>
                            ))}
                    </section>
                );
            })}
        </div>
    );
}
