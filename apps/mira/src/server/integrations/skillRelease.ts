import { skillSourceText } from "@homelab/contracts/miraSkillPackages";
import { miraSkillFileSchema } from "@homelab/contracts/miraSkills";
import {
    sourceDependencyConfigSchema,
    sourceVersionSchema,
} from "@homelab/contracts/sourceDependencies";
import * as v from "valibot";

import information from "../../../../../package.json";
import { gitShaSchema, sourceCommitSchema, treeSchema } from "./github/protocol";
import { githubBlobHash } from "./github/repository";
import { integrationBytes, integrationJson } from "./http";

const configured = v.parse(sourceDependencyConfigSchema, information.config).skills;
const object = v.object({ type: v.picklist(["tag", "commit"]), sha: gitShaSchema });
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });

/**
 * Read complete original skill files from a configured public release, without credentials.
 * @param skill - A skill in the deployed Homelab manifest.
 * @param version - Exact numeric version selected for the task.
 * @param signal - Owning run cancellation and deadline.
 * @returns The peeled tag commit, verified regular Git blobs and their catalog fingerprint.
 */
export async function readSkillRelease(
    skill: string,
    version: string,
    signal: AbortSignal
) {
    const source = Object.hasOwn(configured, skill) ? configured[skill] : undefined;
    if (!source) throw new Error("Choose an upstream skill registered in Homelab.");
    v.parse(sourceVersionSchema, version);
    const { repository, tagPrefix, separator } = source.update;
    const tag = tagPrefix + version.replaceAll(".", separator);
    const json = async (route: string) =>
        integrationJson(
            await fetch("https://api.github.com/repos/" + repository + "/git/" + route, {
                signal,
                redirect: "error",
                headers: { Accept: "application/vnd.github+json" },
            }),
            8_388_608
        );
    const ref = v.parse(
        v.object({ ref: v.literal("refs/tags/" + tag), object }),
        await json("ref/tags/" + encodeURIComponent(tag))
    );
    let target = ref.object;
    for (let depth = 0; target.type === "tag" && depth < 5; depth++) {
        target = v.parse(
            v.object({ sha: v.literal(target.sha), object }),
            await json("tags/" + target.sha)
        ).object;
    }
    if (target.type !== "commit")
        throw new Error("The release tag does not resolve to a commit.");
    const revision = target.sha;
    const commit = v.parse(sourceCommitSchema, await json("commits/" + revision));
    if (commit.sha !== revision) throw new Error("The release commit changed.");
    const tree = v.parse(
        treeSchema,
        await json("trees/" + commit.tree.sha + "?recursive=1")
    );
    if (tree.sha !== commit.tree.sha) throw new Error("The release tree changed.");
    const selected = tree.tree.filter(
        (entry) =>
            entry.type !== "tree" &&
            source.include.some(
                (root) => entry.path === root || entry.path.startsWith(root + "/")
            )
    );
    let total = 0;
    for (const entry of selected) {
        v.parse(miraSkillFileSchema, entry.path);
        if (
            entry.type !== "blob" ||
            !["100644", "100755"].includes(entry.mode) ||
            entry.size === undefined ||
            entry.size === 0 ||
            entry.size > 2_097_152
        )
            throw new Error("Skill sources must be bounded regular files.");
        total += entry.size;
    }
    if (
        total > 8_388_608 ||
        selected.length > 256 ||
        new Set(selected.map((e) => e.path)).size !== selected.length ||
        !selected.some((entry) => entry.path === source.entrypoint) ||
        !source.include.every((root) =>
            selected.some(
                (entry) => entry.path === root || entry.path.startsWith(root + "/")
            )
        )
    )
        throw new Error("Incomplete or oversized upstream skill selection.");
    const files: Record<string, string> = {};
    for (let i = 0; i < selected.length; i += 8) {
        const batch = await Promise.all(
            selected.slice(i, i + 8).map(async (entry) => {
                const path = entry.path
                    .split("/")
                    .map((part) => encodeURIComponent(part))
                    .join("/");
                const response = await fetch(
                    `https://raw.githubusercontent.com/${repository}/${revision}/${path}`,
                    {
                        signal,
                        redirect: "error",
                        headers: { "Accept-Encoding": "identity" },
                    }
                );
                if (!response.ok) {
                    await response.body?.cancel();
                    throw new Error(
                        `Cannot read upstream ${entry.path} (HTTP ${response.status}).`
                    );
                }
                const bytes = await integrationBytes(response, entry.size!);
                if (
                    bytes.byteLength !== entry.size ||
                    githubBlobHash(bytes) !== entry.sha
                )
                    throw new Error("Upstream file failed Git blob verification.");
                const content = decoder.decode(bytes);
                if (content.includes("\0"))
                    throw new Error("Upstream skill file is not UTF-8 text.");
                return [entry.path, content] as const;
            })
        );
        for (const [path, content] of batch) files[path] = content;
    }
    return {
        version,
        tag,
        repository,
        revision,
        files,
        entrypoint: source.entrypoint,
        contentHash: new Bun.CryptoHasher("sha256")
            .update(skillSourceText(files))
            .digest("hex"),
    };
}
