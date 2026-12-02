import { validateMiraSkillPackages } from "@homelab/contracts/miraSkillPackages";
import {
    type AvailableSourceUpdate,
    sourceDependencyConfigSchema,
    sourceVersionSchema,
} from "@homelab/contracts/sourceDependencies";
import * as v from "valibot";

import information from "../../../../../package.json";
import { MiraFailure } from "../data/context";
import { numericOrder } from "../data/sourceUpdates";
import {
    parseSandboxEditPlan,
    resolveSandboxEdit,
    type SandboxEditPlan,
} from "../sandbox/edits";
import { textSplices } from "../sandbox/textSplices";
import { githubTarget } from "./github/configuration";
import { gitShaSchema } from "./github/protocol";
import { integrationBytes } from "./http";
import { readSkillRelease } from "./skillRelease";

const manifestPath = "package.json";
const bundlePath = "apps/mira/src/server/skills/packages.json";
const digest = (text: string) =>
    new Bun.CryptoHasher("sha256").update(text).digest("hex");
const serialize = (value: unknown) => JSON.stringify(value, null, 4) + "\n";
const requestSchema = v.strictObject({
    commit: gitShaSchema,
    skills: v.pipe(
        v.array(
            v.strictObject({
                skill: v.string(),
                pinned: sourceVersionSchema,
                version: sourceVersionSchema,
            })
        ),
        v.minLength(1),
        v.maxLength(Object.keys(information.config.skills).length)
    ),
});

const manifestSchema = v.looseObject({
    config: v.looseObject({
        skills: v.record(
            v.string(),
            v.looseObject({
                version: v.string(),
                revision: gitShaSchema,
                contentHash: v.string(),
            })
        ),
    }),
});

function parseManifest(text: string) {
    const manifest: unknown = JSON.parse(text);
    v.assert(manifestSchema, manifest);
    return manifest;
}

/**
 * Prepare one immutable edit plan from selected public release tags and an exact Homelab base.
 * @param input - Current base commit and selected old/new skill versions from Updates.
 * @param candidates - Verified, fresh versions for this chat or the linked Updates task.
 * @param signal - Deadline and cancellation for every download.
 * @param initial - Optional owned structured plan for other dependencies in a mixed batch.
 * @returns A compatible checked edit document plus compact provenance for the task and chat.
 */
export async function prepareSkillUpdatePlan(
    input: unknown,
    candidates: readonly AvailableSourceUpdate[],
    signal: AbortSignal,
    initial?: Uint8Array
) {
    const { commit, skills } = v.parse(requestSchema, input);
    if (new Set(skills.map((s) => s.skill)).size !== skills.length)
        throw new Error("Choose each skill only once.");
    for (const { skill, pinned, version } of skills) {
        if (
            numericOrder(version, pinned) <= 0 ||
            !candidates.some(
                (row) =>
                    row.dependency === "skills:" + skill &&
                    row.pinned === pinned &&
                    row.available === version
            )
        )
            throw new MiraFailure(
                "CONFLICT",
                "Choose the exact newer skill version offered by Updates for this run."
            );
    }
    const files: SandboxEditPlan["files"] = initial
        ? parseSandboxEditPlan(initial, commit).files
        : [];
    if (files.some((file) => file.path === bundlePath))
        throw new Error("Prepare other dependencies before including upstream skills.");
    const read = async (path: string, maximum: number) =>
        new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(
            await integrationBytes(
                await fetch(
                    `https://raw.githubusercontent.com/${githubTarget.repository}/${commit}/${path}`,
                    {
                        signal,
                        redirect: "error",
                        headers: { "Accept-Encoding": "identity" },
                    }
                ),
                maximum
            )
        );
    const [manifestText, bundleText] = await Promise.all([
        read(manifestPath, 262_144),
        read(bundlePath, 16 * 1024 * 1024),
    ]);
    const prior = files.find((file) => file.path === manifestPath);
    const combined = prior ? resolveSandboxEdit(prior, manifestText) : manifestText;
    if (!combined)
        throw new Error("The combined edit must preserve the Homelab manifest.");
    const manifest = parseManifest(combined);
    const base = parseManifest(manifestText);
    if (JSON.stringify(manifest.config.skills) !== JSON.stringify(base.config.skills))
        throw new Error("The supplied plan already changes skill pins.");
    const configured = v.parse(sourceDependencyConfigSchema, base.config).skills;
    const trusted = v.parse(sourceDependencyConfigSchema, information.config).skills;
    const packages = validateMiraSkillPackages(JSON.parse(bundleText));
    const releases = [];
    for (const { skill, pinned, version } of skills) {
        const entry = packages.find((p) => p.id === skill);
        const installed = configured[skill],
            allowed = trusted[skill];
        if (
            !installed ||
            !allowed ||
            !entry ||
            installed.version !== pinned ||
            installed.version !== entry.version ||
            installed.revision !== entry.revision ||
            JSON.stringify([
                installed.update,
                installed.include,
                installed.entrypoint,
            ]) !== JSON.stringify([allowed.update, allowed.include, allowed.entrypoint])
        )
            throw new Error(
                "The selected skill source or version changed. Refresh Updates and review the target."
            );
        const release = await readSkillRelease(skill, version, signal);
        Object.assign(manifest.config.skills[skill]!, {
            version,
            revision: release.revision,
            contentHash: release.contentHash,
        });
        Object.assign(entry, {
            version,
            revision: release.revision,
            entrypoint: release.entrypoint,
            sources: [
                `https://github.com/${release.repository}/tree/${release.revision}`,
            ],
            files: release.files,
        });
        releases.push({
            skill,
            tag: release.tag,
            revision: release.revision,
            contentHash: release.contentHash,
            files: Object.keys(release.files).length,
        });
    }
    const bundle = serialize(validateMiraSkillPackages(packages));
    const bundleEdit = {
        path: bundlePath,
        beforeSha256: digest(bundleText),
        splices: textSplices(bundleText, bundle),
    };
    if (resolveSandboxEdit(bundleEdit, bundleText) !== bundle)
        throw new Error(
            "The bundled sources could not be reproduced from the edit plan."
        );
    const document = JSON.stringify({
        version: 1,
        commit,
        files: [
            ...files.filter((f) => f !== prior),
            {
                path: manifestPath,
                beforeSha256: digest(manifestText),
                content: serialize(manifest),
            },
            bundleEdit,
        ],
    });
    parseSandboxEditPlan(Buffer.from(document), commit);
    return { document, releases };
}
