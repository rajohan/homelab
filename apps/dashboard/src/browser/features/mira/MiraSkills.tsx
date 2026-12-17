import type { MiraSkillSummary } from "@homelab/contracts/miraSkills";
import {
    Badge,
    CatalogRow,
    EmptyState,
    ErrorNotice,
    Notice,
    OpenArrow,
    QueryStatus,
    SectionPanel,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { BookOpen } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { MiraControlButton } from "./MiraControlButton";
import { SkillDetails } from "./SkillDetails";
import { pauseDetails, useEnableControl } from "./useEnableControl";

/**
 * Manage release-owned guidance with independent pauses and passive previews.
 * @returns Shared cards showing the installed version and owned skill controls.
 */
export function MiraSkills() {
    const [selected, setSelected] = useState<MiraSkillSummary>();
    const query = useQuery({
        queryKey: ["operations", "mira", "skills"],
        queryFn: ({ signal }) => api.mira.skills.list.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const enable = useEnableControl();
    return (
        <SectionPanel icon={BookOpen} title="Skills">
            <QueryStatus query={query} label="Loading skills…" />
            {query.isSuccess && query.data[0]?.compatibility === "offline" && (
                <Notice tone="warning">Connect Mira to enable these skills.</Notice>
            )}
            {query.isSuccess && query.data[0]?.compatibility === "update_required" && (
                <Notice tone="warning">
                    Update Mira to the same skill catalog before enabling guidance.
                </Notice>
            )}
            {query.isSuccess && query.data.length === 0 && (
                <EmptyState message="No skills available." />
            )}
            <ul className="divide-y divide-primary-700/70 empty:hidden">
                {query.data?.map((skill) => (
                    <CatalogRow
                        feedback={
                            enable.variables?.key === skill.control.key &&
                            enable.error && <ErrorNotice error={enable.error} />
                        }
                        key={skill.id}
                        icon={BookOpen}
                        meta={`v${skill.version}`}
                        title={
                            <button
                                type="button"
                                aria-label={`View ${skill.title} skill`}
                                className="arrow-link inline-block min-h-8 max-w-full rounded text-left text-pretty wrap-anywhere text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                                onClick={() => setSelected(skill)}
                            >
                                {skill.title}
                                <OpenArrow />
                            </button>
                        }
                        description={skill.description}
                        status={
                            query.isError ? (
                                <Badge tone="warning">Stale</Badge>
                            ) : (
                                <Badge
                                    tone={skill.control.enabled ? "positive" : "neutral"}
                                >
                                    {skill.control.enabled ? "Enabled" : "Paused"}
                                </Badge>
                            )
                        }
                        menu={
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
        </SectionPanel>
    );
}
