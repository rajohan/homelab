import { execFileSync } from "node:child_process";
import { mkdtempDisposable, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { build } from "esbuild";
import { Data, NtExecutable, NtExecutableResource, Resource } from "resedit";

import manifest from "../package.json" with { type: "json" };

const entrypoints = {
    "mira-device-work": ["companionCli", "runDeviceWork"],
    "mira-computer-worker": ["workerCli", "runComputerWorker"],
} as const;

/**
 * Package a fixed Windows adapter as a Node single-executable application.
 * @param directory - Fresh x64 Windows package directory.
 * @param name - Installed adapter identity also checked by the native supervisors.
 * @returns Path to the versioned executable with its embedded entrypoint.
 */
export async function buildWindowsNodeExecutable(
    directory: string,
    name: keyof typeof entrypoints
): Promise<string> {
    if (
        process.platform !== "win32" ||
        process.arch !== "x64" ||
        process.versions.node !== manifest.engines.node ||
        !path.isAbsolute(directory)
    )
        throw new Error("Use the pinned Windows x64 Node runtime and absolute output.");
    await using scratch = await mkdtempDisposable(
        path.join(tmpdir(), "homelab-node-build-")
    );
    const main = path.join(scratch.path, "main.cjs");
    const blob = path.join(scratch.path, "main.blob");
    const config = path.join(scratch.path, "sea.json");
    const [module, entry] = entrypoints[name];
    await build({
        stdin: {
            contents: `import { ${entry} } from "./${module}"; void ${entry}(process.argv.slice(2));`,
            resolveDir: fileURLToPath(
                new URL("../apps/mira/native/windows/device", import.meta.url)
            ),
        },
        bundle: true,
        platform: "node",
        target: "node" + process.versions.node,
        format: "cjs",
        define: { "import.meta.main": "false" },
        external: ["@trycua/cua-driver"],
        loader: { ".txt": "text" },
        outfile: main,
    });
    await writeFile(
        config,
        JSON.stringify({
            main,
            output: blob,
            execArgvExtension: "none",
            disableExperimentalSEAWarning: true,
        })
    );
    execFileSync(process.execPath, ["--experimental-sea-config", config], {
        windowsHide: true,
        timeout: 120_000,
    });

    // Node 24 locates the embedded RCDATA resource when its documented SEA fuse is set.
    const bytes = await readFile(process.execPath);
    const fuse = "NODE_SEA_FUSE_fce680ab2cc467b6e072b8b5df1996b2:0";
    const offset = bytes.indexOf(fuse);
    if (offset === -1 || offset !== bytes.lastIndexOf(fuse))
        throw new Error(
            "The pinned runtime does not contain the expected Node SEA fuse."
        );
    bytes.write("1", offset + fuse.length - 1, "ascii");
    const exe = NtExecutable.from(bytes, { ignoreCert: true });
    const resources = NtExecutableResource.from(exe);
    resources.replaceResourceEntry({
        type: 10,
        id: "NODE_SEA_BLOB",
        lang: 0,
        codepage: 0,
        bin: Uint8Array.from(await readFile(blob)).buffer,
    });
    const version = Resource.VersionInfo.fromEntries(resources.entries)[0];
    const icon = Resource.IconGroupEntry.fromEntries(resources.entries)[0];
    if (!version || !icon) throw new Error("The Node runtime is missing PE metadata.");
    version.setFileVersion(manifest.version);
    version.setProductVersion(manifest.version);
    for (const language of version.getAvailableLanguages()) {
        version.setStringValues(language, {
            FileDescription: name,
            ProductName: "Homelab",
            OriginalFilename: name + ".exe",
            InternalName: name,
            CompanyName: "Homelab",
        });
    }
    version.outputToResourceEntries(resources.entries);
    const icons = Data.IconFile.from(
        await readFile(new URL("../packages/ui/src/assets/rajohan.ico", import.meta.url))
    );
    Resource.IconGroupEntry.replaceIconsForResource(
        resources.entries,
        icon.id,
        icon.lang,
        icons.icons.map((item) => item.data)
    );
    resources.outputResource(exe);
    const output = path.join(directory, name + ".exe");
    await writeFile(output, Buffer.from(exe.generate()), { flag: "wx" });
    return output;
}
