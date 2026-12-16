import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { AttachmentPreview } from "./AttachmentPreview";
import type { ReadableFile } from "./attachmentUrl";

interface Selection {
    files: readonly ReadableFile[];
    index: number;
}

/** Browse one group without tying the inspector to a virtualized file row.
 * @param returnTo - The source shown by the back button outside a parent inspector.
 * @returns A file opener and the same side panel used by Files.
 */
export function useAttachmentViewer(returnTo: string) {
    const [selection, select] = useInspectorSelection<Selection>();
    function open(file: ReadableFile, files: readonly ReadableFile[] = [file]) {
        const index = files.indexOf(file);
        select(index === -1 ? { files: [file], index: 0 } : { files, index });
    }
    const { files = [], index = 0 } = selection ?? {};
    const file = files[index];
    const navigation =
        files.length > 1
            ? {
                  position: String(index + 1) + " of " + files.length,
                  onPrevious:
                      index > 0 ? () => select({ files, index: index - 1 }) : undefined,
                  onNext:
                      index + 1 < files.length
                          ? () => select({ files, index: index + 1 })
                          : undefined,
                  nextPending: false,
                  nextError: null,
              }
            : undefined;
    return {
        open,
        preview: file && (
            <AttachmentPreview
                file={file}
                returnTo={returnTo}
                navigation={navigation}
                onClose={() => select(undefined)}
            />
        ),
    };
}
