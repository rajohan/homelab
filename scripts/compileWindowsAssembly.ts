import { execFileSync, type ExecFileSyncOptions } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

import manifest from "../package.json" with { type: "json" };

/**
 * Compile a Windows shell with the product release in its assembly, file and manifest.
 * @param compiler - Path to the .NET Framework C# compiler.
 * @param args - Compiler arguments for this executable.
 * @param options - Process options from the calling build.
 */
export function compileWindowsAssembly(
    compiler: string,
    args: string[],
    options: ExecFileSyncOptions
): void {
    const { version } = manifest;
    if (!/^\d+\.\d+\.\d+$/.test(version))
        throw new Error("Invalid Homelab release version.");
    const assemblyVersion = `${version}.0`;
    const template = new URL(
        "../apps/mira/native/windows/app.manifest.in",
        import.meta.url
    );
    const scratch = mkdtempSync(path.join(tmpdir(), "homelab-assembly-"));
    try {
        const manifest = path.join(scratch, "app.manifest");
        const metadata = path.join(scratch, "AssemblyInfo.cs");
        writeFileSync(
            manifest,
            readFileSync(template, "utf8").replace("@ASSEMBLY_VERSION@", assemblyVersion)
        );
        writeFileSync(
            metadata,
            [
                "using System.Reflection;",
                `[assembly: AssemblyVersion("${assemblyVersion}")]`,
                `[assembly: AssemblyInformationalVersion("${version}")]`,
            ].join("\n")
        );
        execFileSync(
            compiler,
            [`/win32manifest:${manifest}`, ...args, metadata],
            options
        );
    } finally {
        rmSync(scratch, { recursive: true, force: true });
    }
}
