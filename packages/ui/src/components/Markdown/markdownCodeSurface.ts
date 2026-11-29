import { CodeNode } from "@lexical/code-core";
import { domOverride, DOMRenderExtension } from "@lexical/html";
import { configExtension, setDOMUnmanaged } from "lexical";

export const markdownCodeSurface = configExtension(DOMRenderExtension, {
    overrides: [
        domOverride(
            [CodeNode],
            {
                $createDOM(_node, next) {
                    const code = next();
                    const header = code.ownerDocument.createElement("span");
                    header.className = "markdown-code-actions not-prose";
                    header.contentEditable = "false";
                    setDOMUnmanaged(header, { captureSelection: true });
                    const lines = code.ownerDocument.createElement("span");
                    lines.className = "markdown-code-lines not-prose";
                    code.append(header, lines);
                    return code;
                },
                $getDOMSlot(_node, dom, next) {
                    const lines = dom.lastElementChild;
                    return lines instanceof HTMLElement
                        ? next().withElement(lines)
                        : next();
                },
                $decorateDOM(node, _previous, dom) {
                    dom.lastElementChild?.classList.toggle(
                        "language-css",
                        node.getLanguage() === "css"
                    );
                },
            },
            { disabledForSession: () => true }
        ),
    ],
});
