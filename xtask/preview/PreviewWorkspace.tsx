import { InspectorTarget } from "@homelab/ui";
import { type PropsWithChildren, useState } from "react";

/** Give all examples in the frame the dashboard's shared inspector column.
 * @param props - The selected example or all its states.
 * @returns The preview list and its responsive detail pane.
 */
export function PreviewWorkspace({ children }: PropsWithChildren) {
    const [target, setTarget] = useState<HTMLDivElement | null>(null);
    return (
        <InspectorTarget value={target}>
            <main id="main-content" className="flex min-h-dvh min-w-0">
                <div className="workspace-primary grid min-w-0 flex-1 content-start gap-4 p-4">
                    {children}
                </div>
                <div ref={setTarget} className="inspection-area [--chat-inset:1rem]" />
            </main>
        </InspectorTarget>
    );
}
