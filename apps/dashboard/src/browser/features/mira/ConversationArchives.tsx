import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { ConversationRows } from "./ConversationRows";
import { SidebarSection } from "./SidebarSection";

/** Keep manually archived chats separate from threads filed by completed tasks.
 * @param props - The same search applied to active conversations.
 * @returns Independently paged sections with counts from a single snapshot.
 */
export function ConversationArchives({ search }: { readonly search: string }) {
    const filter = { archived: true, ...(search && { search }) } as const;
    const { data } = useQuery({
        queryKey: ["operations", "mira", "conversations", "count", search],
        queryFn: ({ signal }) => api.mira.conversations.count.query(filter, { signal }),
    });
    return (
        <>
            <SidebarSection
                id="archived"
                title="Archived"
                count={data && data.count - data.taskCount}
                drop={{ archive: true }}
                initiallyOpen={false}
                forceOpen={!!search}
            >
                <ConversationRows
                    filter={{ ...filter, archiveSource: "manual" }}
                    place="archived"
                    empty={
                        search
                            ? "No archived conversations match your search."
                            : "No archived conversations."
                    }
                />
            </SidebarSection>
            <SidebarSection
                id="task-archive"
                title="Task archive"
                count={data?.taskCount}
                initiallyOpen={false}
                forceOpen={!!search}
            >
                <ConversationRows
                    filter={{ ...filter, archiveSource: "tasks" }}
                    place="task-archive"
                    empty={
                        search
                            ? "No task conversations match your search."
                            : "No archived task conversations."
                    }
                />
            </SidebarSection>
        </>
    );
}
