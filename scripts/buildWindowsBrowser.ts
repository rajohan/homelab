import { execFileSync } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import * as fileScripts from "@homelab/contracts/miraBrowserFileScripts";

import { config } from "../package.json";
import { buildWindowsBrowserChrome } from "./buildWindowsBrowserChrome";
import { compileWindowsAssembly } from "./compileWindowsAssembly";

/** Compile the page-only browser worker and stage its pinned x64 WebView2 engine.
 * @param directory - Qualified Windows package output containing the verified WebView2 SDK.
 * @returns Completion after the worker and its fixed runtime are present.
 */
export async function buildWindowsBrowser(directory: string) {
    const system = process.env.SystemRoot ?? process.env.SYSTEMROOT;
    if (
        process.platform !== "win32" ||
        process.arch !== "x64" ||
        !system ||
        !path.isAbsolute(system) ||
        !path.isAbsolute(directory)
    )
        throw new Error(
            "The browser requires an absolute Windows x64 package directory."
        );
    const root = fileURLToPath(new URL("..", import.meta.url));
    const source = path.join(root, "apps/mira/native/windows");
    const scratch = await mkdtemp(path.join(tmpdir(), "homelab-browser-build-"));
    const version = config.windows.browserRuntime.version;
    if (!/^\d+\.\d+\.\d+\.\d+$/.test(version))
        throw new Error("Invalid fixed WebView2 runtime version.");
    try {
        const stamp = path.join(scratch, "BrowserBuild.cs");
        const fileProtocol = path.join(scratch, "browser-files.json");
        await writeFile(fileProtocol, JSON.stringify(fileScripts));
        await writeFile(
            stamp,
            'internal static class BrowserBuild {internal const string RuntimeVersion = "' +
                version +
                '";}'
        );
        compileWindowsAssembly(
            path.join(system, "Microsoft.NET/Framework64/v4.0.30319/csc.exe"),
            [
                "/nologo",
                "/target:winexe",
                "/platform:x64",
                "/warnaserror+",
                "/optimize+",
                "/reference:System.Windows.Forms.dll",
                "/reference:System.Drawing.dll",
                "/reference:System.Web.Extensions.dll",
                ...["Core", "WinForms"].map(
                    (name) =>
                        "/reference:" +
                        path.join(directory, "Microsoft.Web.WebView2." + name + ".dll")
                ),
                "/win32icon:" + path.join(root, "packages/ui/src/assets/rajohan.ico"),
                ...(await buildWindowsBrowserChrome(root, scratch)),
                "/resource:" + path.join(source, "browser-network.pac") + ",network.pac",
                "/resource:" + fileProtocol + ",browser-files.json",
                "/out:" + path.join(directory, "mira-browser.exe"),
                stamp,
                ...[
                    "BrowserProtocol.cs",
                    "BrowserRuntime.cs",
                    "BrowserWindow.cs",
                    "BrowserViewport.cs",
                    "BrowserSurface.cs",
                    "BrowserSurfacePipe.cs",
                    "BrowserChrome.cs",
                    "BrowserContextMenu.cs",
                    "MiraWindow.cs",
                    "PackagedDesktopPage.cs",
                    "BrowserInput.cs",
                    "BrowserDevTools.cs",
                    "BrowserFiles.cs",
                    "BrowserSecurityPrompt.cs",
                    "BrowserTaskbar.cs",
                    "InstallationLease.cs",
                    "NativeWindows.cs",
                ].map((name) => path.join(source, name)),
            ],
            { windowsHide: true, timeout: 45_000 }
        );
        execFileSync(
            path.join(system, "System32/WindowsPowerShell/v1.0/powershell.exe"),
            [
                "-NoProfile",
                "-NonInteractive",
                "-File",
                path.join(root, "scripts/setupBrowserRuntime.ps1"),
                "-Destination",
                directory,
                "-Scratch",
                scratch,
            ],
            {
                windowsHide: true,
                timeout: 300_000,
                maxBuffer: 65_536,
                env: {
                    ...process.env,
                    PSModulePath: path.join(
                        system,
                        "System32/WindowsPowerShell/v1.0/Modules"
                    ),
                },
            }
        );
    } finally {
        await rm(scratch, { force: true, recursive: true });
    }
}
