import {
    $addUpdateTag,
    $hasUpdateTag,
    $onUpdate,
    BEFORE_INPUT_COMMAND,
    COMMAND_PRIORITY_CRITICAL,
    KEY_DOWN_COMMAND,
    type LexicalEditor,
    mergeRegister,
    RootNode,
    SKIP_DOM_SELECTION_TAG,
    SKIP_SCROLL_INTO_VIEW_TAG,
} from "lexical";

/** Let WebKit position the page on focus. Subsequent selection updates only reveal
 * the insertion point inside the composer and its scrollable Markdown blocks.
 * @param editor - The active native-scrolling chat editor.
 * @returns Cleanup for the editor update hooks.
 */
export function registerFieldScroll(editor: LexicalEditor) {
    function $keepScrollLocal() {
        const root = editor.getRootElement();
        if (
            !root ||
            root !== root.ownerDocument.activeElement ||
            $hasUpdateTag(SKIP_DOM_SELECTION_TAG) ||
            $hasUpdateTag(SKIP_SCROLL_INTO_VIEW_TAG)
        )
            return false;
        $addUpdateTag(SKIP_SCROLL_INTO_VIEW_TAG);
        $onUpdate(() => {
            const selection = root.ownerDocument.getSelection();
            if (
                !selection?.isCollapsed ||
                !selection.rangeCount ||
                !root.contains(selection.anchorNode)
            )
                return;
            const range = selection.getRangeAt(0);
            let element =
                range.startContainer instanceof HTMLElement
                    ? range.startContainer
                    : range.startContainer.parentElement;
            while (element && root.contains(element)) {
                if (
                    element.scrollHeight > element.clientHeight ||
                    element.scrollWidth > element.clientWidth
                ) {
                    const rect = range.getBoundingClientRect();
                    const line = rect.height
                        ? rect
                        : (range.startContainer instanceof Element
                              ? range.startContainer
                              : range.startContainer.parentElement
                          )?.getBoundingClientRect();
                    if (!line?.height) return;
                    const box = element.getBoundingClientRect();
                    const top = box.top + element.clientTop,
                        left = box.left + element.clientLeft;
                    element.scrollBy({
                        top:
                            Math.min(0, line.top - top) +
                            Math.max(0, line.bottom - top - element.clientHeight),
                        left:
                            Math.min(0, line.left - left) +
                            Math.max(0, line.right - left - element.clientWidth),
                        behavior: "instant",
                    });
                }
                element = element.parentElement;
            }
        });
        return false;
    }

    return mergeRegister(
        editor.registerNodeTransform(RootNode, $keepScrollLocal),
        editor.registerCommand(
            BEFORE_INPUT_COMMAND,
            $keepScrollLocal,
            COMMAND_PRIORITY_CRITICAL
        ),
        editor.registerCommand(
            KEY_DOWN_COMMAND,
            $keepScrollLocal,
            COMMAND_PRIORITY_CRITICAL
        )
    );
}
