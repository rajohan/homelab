import type { ReactNode } from "react";

import { CopyTextButton } from "../Button/CopyTextButton";

/** Frame read-only code and patches with the Markdown editor's toolbar and palette.
 * @param props - File controls, source language, exact copyable text and rendered lines.
 * @returns One toolbar above the caller's scrolling or wrapping code surface.
 */
export function CodeBlock({
    header,
    language,
    copy,
    toggle,
    children,
}: {
    readonly header?: ReactNode;
    readonly language?: string | undefined;
    readonly copy?: { text: string; label: string } | undefined;
    readonly toggle?: {
        expanded: boolean;
        onToggle: (button: HTMLButtonElement) => void;
    };
    readonly children: ReactNode;
}) {
    const heading = (
        <>
            {header}
            {language !== undefined && (
                <span
                    className={`truncate font-mono text-xs text-primary-300 ${header ? "hidden shrink-0 @min-[28rem]/code-block:block" : ""}`}
                >
                    {language}
                </span>
            )}
        </>
    );
    return (
        <div className="markdown-code-block not-prose @container/code-block min-w-0">
            <div className="markdown-code-actions" data-toggle={toggle ? "" : undefined}>
                {toggle ? (
                    <button
                        type="button"
                        aria-expanded={toggle.expanded}
                        onClick={(event) => toggle.onToggle(event.currentTarget)}
                        className="flex min-h-11 min-w-0 flex-1 cursor-pointer flex-wrap items-center gap-x-2 gap-y-0.5 px-3 py-1 text-left text-sm hover:bg-white/8 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400"
                    >
                        {heading}
                    </button>
                ) : (
                    heading
                )}
                {copy && <CopyTextButton {...copy} iconOnly />}
            </div>
            {children}
        </div>
    );
}
