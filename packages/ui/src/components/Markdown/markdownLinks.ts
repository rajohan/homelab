import { parseMarkdown } from "@homelab/markdown/syntax";
import {
    $isAutoLinkNode,
    $isLinkNode,
    type LinkMatcher,
    type LinkNode,
} from "@lexical/link";
import type { LexicalNode } from "lexical";

/** Find a visible link, ignoring an address the operator deliberately unlinked.
 * @param node - Text or element under the caret or pointer.
 * @returns The nearest active link, if present.
 */
export function $editableLink(node: LexicalNode): LinkNode | undefined {
    const link = [node, ...node.getParents()].find((n) => $isLinkNode(n));
    return $isAutoLinkNode(link) && link.getIsUnlinked() ? undefined : link;
}

/** Recognize web addresses suitable for automatic Markdown links.
 * @param value - Text to use as the destination.
 * @returns Whether it is an absolute web URL without embedded credentials.
 */
export function webAddress(value: string) {
    if (!/^https?:\/\/[^\s\\]+$/i.test(value) || !URL.canParse(value)) return false;
    const url = new URL(value);
    return !url.username && !url.password;
}

/** Match a web address using the same Markdown rules as paste, including local hosts.
 * @param text - The current run of prose.
 * @returns The first address and its offsets, or null for plain text.
 */
export const matchWebAddress: LinkMatcher = (text) => {
    const candidate = /(?:^|\s)((?:https?:\/\/|www\.)[^\s\\<>`]+)/i.exec(text);
    if (!candidate) return null;
    const word = candidate[1]!;
    const block = parseMarkdown(word).children[0];
    const link = block?.type === "paragraph" ? block.children[0] : null;
    const length = link?.position?.end.offset;
    if (link?.type !== "link" || !length || !webAddress(link.url)) return null;
    return {
        index: candidate.index + candidate[0].length - word.length,
        length,
        text: word.slice(0, length),
        url: /^www\./i.test(word) ? "https://" + word.slice(0, length) : link.url,
    };
};
