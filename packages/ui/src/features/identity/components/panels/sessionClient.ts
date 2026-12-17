import { AppWindow, Monitor, Smartphone, Tablet } from "lucide-react";

/** Shorten common browser identifiers for display only. The original remains available for comparison.
 * @param userAgent - The untrusted client label recorded by Auth at sign-in.
 * @returns A device hint and a readable name, with no effect on session identity or permissions.
 */
export function sessionClient(userAgent: string) {
    const tablet = /iPad|Tablet|Android(?!.*Mobile)/i.test(userAgent);
    const phone = /iPhone|iPod|Android|Mobile/i.test(userAgent);
    const browser = [
        [/Edg(?:e|A|iOS)?\//i, "Edge"],
        [/OPR\//i, "Opera"],
        [/Firefox\/|FxiOS\//i, "Firefox"],
        [/Chrome\/|CriOS\//i, "Chrome"],
        [/Version\/.*Safari\//i, "Safari"],
    ] as const;
    const systems = [
        [/iPad/i, "iPad"],
        [/iPhone|iPod/i, "iPhone"],
        [/Android/i, "Android"],
        [/Windows/i, "Windows"],
        [/CrOS/i, "ChromeOS"],
        [/Macintosh|Mac OS X/i, "macOS"],
        [/Linux/i, "Linux"],
    ] as const;
    const client = browser.find(([token]) => token.test(userAgent))?.[1];
    const system = systems.find(([token]) => token.test(userAgent))?.[1];
    let icon = system ? Monitor : AppWindow;
    if (tablet) icon = Tablet;
    else if (phone) icon = Smartphone;
    let name = userAgent.trim() || "Unknown browser";
    if (client) name = system ? client + " on " + system : client;
    else if (name.length > 52) name = system ? "Browser on " + system : "Browser session";
    return { name, icon };
}
