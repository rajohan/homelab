import type { MiraSkillSummary } from "@homelab/contracts/miraSkills";
import {
    Badge,
    BreakableName,
    CatalogRow,
    EmptyState,
    ErrorNotice,
    Notice,
    OpenArrow,
    QueryStatus,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { BookOpen } from "lucide-react";

import { api } from "../../api/client";
import { useInspectorSelection } from "../../layout/useInspectorSelection";
import { InventoryToolbar } from "../operations/InventoryToolbar";
import { MiraControlButton } from "./MiraControlButton";
import { SkillDetails } from "./SkillDetails";
import { SKILL_ICONS } from "./skillIcons";
import { pauseDetails, useEnableControl } from "./useEnableControl";

/**
 * Manage release-owned guidance with independent pauses and passive previews.
 * @returns Shared cards showing the installed version and owned skill controls.
 */
export function MiraSkills() {
    const [selected, setSelected] = useInspectorSelection<MiraSkillSummary>();
    const query = useQuery({
        queryKey: ["operations", "mira", "skills"],
        queryFn: ({ signal }) => api.mira.skills.list.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const enable = useEnableControl();
    return (
        <>
            <InventoryToolbar title="Skills" icon={BookOpen} />
            <div className="space-y-3 p-4 sm:p-5">
                <QueryStatus query={query} label="Loading skills…" />
                {query.isSuccess && query.data[0]?.compatibility === "offline" && (
                    <Notice tone="warning">Connect Mira to enable these skills.</Notice>
                )}
                {query.isSuccess &&
                    query.data[0]?.compatibility === "update_required" && (
                        <Notice tone="warning">
                            Update Mira to the same skill catalog before enabling
                            guidance.
                        </Notice>
                    )}
                {query.isSuccess && query.data.length === 0 && (
                    <EmptyState message="No skills available." />
                )}
                <ul className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,18rem),1fr))] gap-3 empty:hidden">
                    {query.data?.map((skill) => (
                        <CatalogRow
                            feedback={
                                enable.variables?.key === skill.control.key &&
                                enable.error && <ErrorNotice error={enable.error} />
                            }
                            key={skill.id}
                            icon={SKILL_ICONS[skill.id]}
                            title={
                                <button
                                    type="button"
                                    aria-label={`View ${skill.title} skill`}
                                    className="title-link -my-1 block py-1"
                                    onClick={() => setSelected(skill)}
                                >
                                    <BreakableName>{skill.title}</BreakableName>
                                    <OpenArrow />
                                </button>
                            }
                            description={skill.description}
                            meta={
                                <span className="flex flex-wrap gap-x-2 gap-y-1">
                                    <span>v{skill.version}</span>
                                    <span>
                                        {skill.files.length}{" "}
                                        {skill.files.length === 1 ? "file" : "files"}
                                    </span>
                                </span>
                            }
                            status={
                                query.isError ? (
                                    <Badge tone="warning">Stale</Badge>
                                ) : (
                                    <Badge
                                        tone={
                                            skill.control.enabled ? "positive" : "neutral"
                                        }
                                    >
                                        {skill.control.enabled ? "Enabled" : "Paused"}
                                    </Badge>
                                )
                            }
                            actions={
                                (skill.control.enabled ||
                                    skill.compatibility === "available") && (
                                    <MiraControlButton
                                        control={skill.control}
                                        title={skill.title}
                                        enable={enable}
                                        disabled={query.isError}
                                    />
                                )
                            }
                        >
                            {pauseDetails(skill.control)}
                        </CatalogRow>
                    ))}
                </ul>
                {selected && (
                    <SkillDetails
                        key={selected.id}
                        skill={selected}
                        onClose={() => setSelected(undefined)}
                    />
                )}
            </div>
        </>
    );
}
