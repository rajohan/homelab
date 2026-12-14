import { Button } from "@homelab/ui";
import { RotateCcw } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { examples } from "./examples";

const sizes = [
    "390×844",
    "320×640",
    "280×540",
    "573×700",
    "820×1180",
    "844×390",
    "1440×900",
    "1920×1080",
];
const components = Object.keys(examples);
const initial = new URLSearchParams(location.search);

/** Resize a real browsing context so media queries, viewport units and dialogs use the selected size.
 * @returns The local component selector and its isolated preview.
 */
export function Gallery() {
    const [component, setComponent] = useState(
        components.find((c) => c === initial.get("component")) ?? components[0] ?? ""
    );
    const states = Object.keys(examples[component] ?? {});
    const [state, setState] = useState(
        states.find((s) => s === initial.get("state")) ?? ""
    );
    const [size, setSize] = useState(
        sizes.find((s) => s === initial.get("size")) ?? "390×844"
    );
    const [fit, setFit] = useState(true);
    const [reset, setReset] = useState(0);
    const frame = useRef<HTMLIFrameElement>(null);
    const [width, height] = size.split("×").map(Number);
    useLayoutEffect(() => {
        history.replaceState(
            null,
            "",
            "?" + new URLSearchParams({ component, state, size }).toString()
        );
    }, [component, state, size]);
    useLayoutEffect(() => {
        frame.current?.contentWindow?.dispatchEvent(new Event("preview-change"));
    }, [component, state, reset]);
    useLayoutEffect(() => {
        const element = frame.current;
        const box = element?.parentElement;
        if (!element || !box) return;
        const scale = () => {
            const zoom = fit
                ? Math.min(
                      1,
                      box.clientWidth / element.offsetWidth,
                      box.clientHeight / element.offsetHeight
                  )
                : 1;
            element.style.transform = "scale(" + zoom + ")";
        };
        scale();
        const observer = new ResizeObserver(scale);
        observer.observe(box);
        return () => observer.disconnect();
    }, [fit, size]);
    return (
        <main className="flex h-dvh flex-col bg-primary-900">
            <header className="preview-bar flex flex-wrap items-end gap-3 border-b border-primary-700 bg-primary-950 p-3 text-sm">
                <label className="grid min-w-0 gap-1">
                    Component
                    <select
                        value={component}
                        onChange={(event) => {
                            setComponent(event.target.value);
                            setState("");
                        }}
                    >
                        {components.map((name) => (
                            <option key={name}>{name}</option>
                        ))}
                    </select>
                </label>
                <label className="grid min-w-0 gap-1">
                    State
                    <select
                        value={state}
                        onChange={(event) => setState(event.target.value)}
                    >
                        <option value="">All states</option>
                        {states.map((name) => (
                            <option key={name}>{name}</option>
                        ))}
                    </select>
                </label>
                <label className="grid min-w-0 gap-1">
                    Size
                    <select
                        value={size}
                        onChange={(event) => setSize(event.target.value)}
                    >
                        {sizes.map((name) => (
                            <option key={name}>{name}</option>
                        ))}
                    </select>
                </label>
                <label className="flex h-10 items-center gap-2">
                    <input
                        type="checkbox"
                        checked={fit}
                        onChange={(event) => setFit(event.target.checked)}
                    />
                    Fit
                </label>
                <Button
                    variant="secondary"
                    icon={RotateCcw}
                    onClick={() => setReset(reset + 1)}
                >
                    Reset
                </Button>
            </header>
            <div
                className={
                    fit
                        ? "relative m-3 min-h-0 flex-1 overflow-hidden"
                        : "m-3 min-h-0 flex-1 overflow-auto"
                }
            >
                <iframe
                    ref={frame}
                    width={width}
                    height={height}
                    title={`Preview of ${component} · ${state || "All states"}`}
                    className={
                        fit
                            ? "absolute top-1/2 left-1/2 max-w-none -translate-x-1/2 -translate-y-1/2"
                            : "max-w-none"
                    }
                    src="/?frame"
                />
            </div>
        </main>
    );
}
