import type { MiraSkillSummary } from "@homelab/contracts/miraSkills";
import {
    ActionGroup,
    Badge,
    BreakableName,
    Button,
    buttonStyles,
    ErrorNotice,
    LoadingState,
    MarkdownComponentsContext,
    Modal,
    Select,
    TextFilePreview,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { BookOpen, ChevronLeft, ChevronRight, ExternalLink } from "lucide-react";
import { useRef, useState } from "react";

import { api } from "../../api/client";
import { SkillFileLink } from "./SkillFileLink";
import { SkillNavigation } from "./skillNavigation";

/**
 * Preview unchanged installed source in bounded segments without enabling or executing it.
 * @returns A shared file preview with separate integration notes, navigation and pinned source links.
 */
export function SkillDetails({
    skill,
    onClose,
}: {
    readonly skill: MiraSkillSummary;
    readonly onClose: () => void;
}) {
    const body = useRef<HTMLElement>(null);
    const [file, setFile] = useState(skill.entrypoint);
    const [offsets, setOffsets] = useState([0]);
    const offset = offsets.at(-1)!;
    const markdown = file.endsWith(".md");
    function showSection(next: number[]) {
        body.current?.focus();
        body.current?.scrollTo(0, 0);
        setOffsets(next);
    }
    function openFile(path: string) {
        setFile(path);
        showSection([0]);
    }
    const read = (start: number) =>
        api.mira.skills.read.query({
            id: skill.id,
            packageHash: skill.packageHash,
            file,
            offset: start,
        });
    const query = useQuery({
        queryKey: [
            "operations",
            "mira",
            "skill",
            skill.id,
            skill.packageHash,
            file,
            offset,
        ],
        queryFn: async () => {
            // Keep tables and fenced blocks together, with a strict bound per view.
            let { content, nextOffset, totalCharacters } = await read(offset);
            for (let pages = 1; markdown && pages < 3 && nextOffset !== null; pages++) {
                const next = await read(nextOffset);
                content += next.content;
                nextOffset = next.nextOffset;
            }
            return { content, nextOffset, totalCharacters };
        },
        retry: false,
    });
    return (
        <Modal
            icon={BookOpen}
            title={skill.title}
            titleAccessory={<Badge>{skill.version}</Badge>}
            contentRef={body}
            size="detail"
            onClose={onClose}
        >
            <div className="space-y-3">
                {skill.integration && (
                    <details className="text-sm text-primary-300">
                        <summary className="cursor-pointer rounded-md py-3 font-medium text-accent-300 hover:text-accent-200 focus-visible:outline-offset-0">
                            Integration notes
                        </summary>
                        <p className="pb-2 leading-6 wrap-anywhere">
                            {skill.integration}
                        </p>
                    </details>
                )}
                {skill.files.length > 1 && (
                    <Select
                        label="Skill file"
                        value={file}
                        onChange={openFile}
                        options={skill.files.map((entry) => ({
                            value: entry.path,
                            label: (
                                <span className="block wrap-anywhere whitespace-normal">
                                    <BreakableName>{entry.path}</BreakableName>
                                </span>
                            ),
                        }))}
                    />
                )}
                {query.error && <ErrorNotice error={query.error} />}
                {query.isPending && <LoadingState label="Loading skill file…" />}
                {query.data && (
                    <>
                        <SkillNavigation value={{ file, files: skill.files, openFile }}>
                            <MarkdownComponentsContext value={{ a: SkillFileLink }}>
                                <TextFilePreview
                                    key={file}
                                    name={file}
                                    mediaType={markdown ? "text/markdown" : "text/plain"}
                                    text={query.data.content}
                                    section
                                    hideFrontMatter={offset === 0}
                                />
                            </MarkdownComponentsContext>
                        </SkillNavigation>
                        {(offset > 0 || query.data.nextOffset !== null) && (
                            <ActionGroup>
                                <Button
                                    icon={ChevronLeft}
                                    variant="secondary"
                                    disabled={offsets.length <= 1}
                                    onClick={() => showSection(offsets.slice(0, -1))}
                                >
                                    Previous section
                                </Button>
                                <span className="self-center text-center text-sm text-primary-400">
                                    Characters {offset + 1}–
                                    {offset + query.data.content.length} of{" "}
                                    {query.data.totalCharacters}
                                </span>
                                <Button
                                    icon={ChevronRight}
                                    variant="primary"
                                    disabled={query.data.nextOffset === null}
                                    onClick={() => {
                                        const next = query.data?.nextOffset;
                                        if (next === null || next === undefined) return;
                                        showSection([...offsets, next]);
                                    }}
                                >
                                    Next section
                                </Button>
                            </ActionGroup>
                        )}
                    </>
                )}
                <ActionGroup>
                    {skill.sources.map((url) => (
                        <a
                            key={url}
                            href={url}
                            target="_blank"
                            rel="noreferrer"
                            className={buttonStyles({ variant: "secondary" })}
                        >
                            <ExternalLink size={16} aria-hidden="true" />
                            {url.includes("/blob/")
                                ? url.split("/").at(-1)
                                : "Repository"}
                        </a>
                    ))}
                </ActionGroup>
            </div>
        </Modal>
    );
}
