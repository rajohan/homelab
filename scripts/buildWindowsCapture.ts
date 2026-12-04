import { mkdir, realpath, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { buildWindowsNativeResources } from "./buildWindowsNativeResources.ts";

/**
 * Compile the window-only capture candidate with the installed Windows SDK and Visual C++ tools.
 * @param directory - Absolute caller-owned build output, separate from distributed release files.
 * @returns The native qualification executable; no compiler or package is downloaded.
 */
export async function buildWindowsCapture(directory: string): Promise<string> {
    if (
        process.platform !== "win32" ||
        process.arch !== "x64" ||
        !path.isAbsolute(directory)
    )
        throw new Error("Window capture qualification requires Windows x64 output.");
    const root = await realpath(fileURLToPath(new URL("..", import.meta.url)));
    await mkdir(directory, { recursive: true });
    directory = await realpath(directory);
    const executable = path.join(directory, "mira-window-capture.exe");
    const response = path.join(directory, "capture.rsp");
    await writeFile(
        response,
        [
            "/nologo",
            "/std:c++20",
            "/EHsc",
            "/W4",
            "/WX",
            "/O2",
            "/MT",
            "/permissive-",
            "/guard:cf",
            "/sdl",
            "/DUNICODE",
            "/D_UNICODE",
            "/DNOMINMAX",
            `/Fo:${quoted(path.join(directory, "capture.obj"))}`,
            `/Fe:${quoted(executable)}`,
            quoted(path.join(root, "apps/mira/native/windows-capture/Capture.cpp")),
            "/link",
            "version.res",
            "/SUBSYSTEM:CONSOLE",
            "/DYNAMICBASE",
            "/NXCOMPAT",
            "/HIGHENTROPYVA",
            "d3d11.lib",
            "dwmapi.lib",
            "dxgi.lib",
            "windowsapp.lib",
            "windowscodecs.lib",
            "ole32.lib",
            "user32.lib",
        ].join(" ")
    );
    await buildWindowsNativeResources(directory, path.basename(response));
    return executable;
}

function quoted(value: string) {
    return `"${value}"`;
}

if (import.meta.main) {
    const [directory, ...extra] = process.argv.slice(2);
    if (!directory || extra.length > 0)
        throw new Error("Provide one absolute build directory.");
    console.info(await buildWindowsCapture(directory));
}
