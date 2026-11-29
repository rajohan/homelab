export const markdownCodeLanguages = [
    "css",
    "csharp",
    "diff",
    "go",
    "ini",
    "powershell",
    "rust",
    "dockerfile",
    "html",
    "javascript",
    "json",
    "markdown",
    "python",
    "shell",
    "sql",
    "typescript",
    "xml",
    "yaml",
].toSorted();

const aliases: Readonly<Record<string, string>> = {
    bash: "shell",
    sh: "shell",
    zsh: "shell",
    js: "javascript",
    jsx: "javascript",
    ts: "typescript",
    tsx: "typescript",
    py: "python",
    md: "markdown",
    yml: "yaml",
    toml: "ini",
    ps1: "powershell",
    rs: "rust",
    cs: "csharp",
    patch: "diff",
};

/** Resolve a fenced language label to the shared editor and viewer grammar.
 * @param language - An author's language name or abbreviation.
 * @returns The canonical grammar name, or the original name for an unknown language.
 */
export function markdownLanguage(language: string) {
    const key = language.toLowerCase();
    if (Object.hasOwn(aliases, key)) return aliases[key]!;
    return markdownCodeLanguages.includes(key) ? key : language;
}
