/** Provide the shared typography for rendered documents and editable Markdown.
 * @param tone - The surrounding surface contrast.
 * @returns The content class list.
 */
export function markdownContentStyles(tone: "default" | "onAccent" = "default") {
    return `markdown-content prose prose-sm text-base leading-6 max-w-none wrap-anywhere prose-invert prose-a:font-semibold prose-a:no-underline prose-code:before:content-none prose-code:after:content-none prose-pre:overflow-x-auto prose-pre:bg-primary-950/60 [&_table]:block [&_table]:overflow-x-auto ${tone === "onAccent" ? "prose-headings:text-white prose-p:text-white prose-a:text-white prose-a:hover:text-accent-200 prose-strong:text-white prose-code:text-white prose-th:text-white prose-td:text-white/90" : "prose-headings:text-primary-100 prose-p:text-primary-200 prose-a:text-accent-300 prose-a:hover:text-link-hover prose-th:text-primary-200 prose-td:text-primary-300"}`;
}
