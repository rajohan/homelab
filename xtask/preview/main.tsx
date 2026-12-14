import { createRoot } from "react-dom/client";

import { examples } from "./examples";
import { Gallery } from "./Gallery";
import "./styles.css";

const target = document.querySelector("#root");
if (!target) throw new Error("Missing preview root.");
const root = createRoot(target);
// The outer page owns the link. Remount examples without reloading the frame
// or adding entries to the browser's history when the selection changes.
let revision = 0;
function showExamples() {
    const params = new URLSearchParams(parent.location.search);
    const component = params.get("component") ?? "";
    if (!Object.hasOwn(examples, component)) return;
    const selected = params.get("state");
    root.render(
        <main key={++revision} className="grid gap-4 p-4">
            {Object.entries(examples[component] ?? {})
                .filter(([name]) => !selected || name === selected)
                .map(([label, example]) => (
                    <section key={label} className="min-w-0 space-y-3">
                        {!selected && (
                            <h2 className="text-sm font-medium text-primary-400">
                                {label}
                            </h2>
                        )}
                        {example}
                    </section>
                ))}
        </main>
    );
}
if (globalThis.frameElement) {
    globalThis.addEventListener("preview-change", showExamples);
    showExamples();
} else {
    root.render(<Gallery />);
}
