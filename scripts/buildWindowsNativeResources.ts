import { execFileSync } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";

import manifest from "../package.json" with { type: "json" };

/**
 * Compile the shared PE version resource and optionally link a Visual C++ response file.
 * @param directory - Absolute compiler scratch directory.
 * @param responseFile - Optional C++ compiler response file in the same directory.
 * @returns The version resource for a native linker.
 */
export async function buildWindowsNativeResources(
    directory: string,
    responseFile?: string
) {
    const system = process.env.SystemRoot ?? process.env.SYSTEMROOT;
    const programs = process.env["ProgramFiles(x86)"];
    if (!system || !programs || !path.isAbsolute(system) || !path.isAbsolute(programs))
        throw new Error("Windows compiler discovery is unavailable.");
    const installation = execFileSync(
        path.join(programs, "Microsoft Visual Studio/Installer/vswhere.exe"),
        [
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ],
        { encoding: "utf8", windowsHide: true, timeout: 10_000, maxBuffer: 16 * 1024 }
    ).trim();
    if (!path.isAbsolute(installation)) throw new Error("Visual C++ tools are missing.");
    const developer = path.join(installation, "Common7/Tools/VsDevCmd.bat");
    if (
        !path.isAbsolute(directory) ||
        [directory, developer, system].some((value) => /["%!\r\n&|<>^]/.test(value)) ||
        (responseFile !== undefined && !/^[a-zA-Z0-9_-]+\.rsp$/.test(responseFile))
    ) {
        throw new Error("Unsupported compiler path.");
    }
    const { version } = manifest;
    if (!/^\d+\.\d+\.\d+$/.test(version))
        throw new Error("Invalid Homelab release version.");
    const template = await readFile(
        new URL("../apps/mira/native/windows/version.rc.in", import.meta.url),
        "utf8"
    );
    await writeFile(
        path.join(directory, "version.rc"),
        template
            .replaceAll("@VERSION@", version)
            .replaceAll("@VERSION_WORDS@", `${version.replaceAll(".", ",")},0`)
    );
    const commands = [
        `call "${developer}" -no_logo -arch=amd64 -host_arch=amd64`,
        "rc.exe /nologo /fo version.res version.rc",
    ];
    if (responseFile) commands.push(`cl.exe @"${responseFile}"`);
    await writeFile(
        path.join(directory, "native-build.cmd"),
        [
            "@echo off",
            ...commands.flatMap((command) => [
                command,
                "if errorlevel 1 exit /b %errorlevel%",
            ]),
            "exit /b 0",
        ].join("\r\n")
    );
    execFileSync(
        path.join(system, "System32/cmd.exe"),
        ["/d", "/c", "native-build.cmd"],
        {
            cwd: directory,
            windowsHide: true,
            timeout: 5 * 60_000,
            maxBuffer: 128 * 1024,
        }
    );
    return path.join(directory, "version.res");
}
