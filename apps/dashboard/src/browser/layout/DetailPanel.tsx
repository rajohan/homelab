import { Inspector, InspectorPage, LoadingState, RetryNotice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowUpRight } from "lucide-react";
import { useState } from "react";

import { type Detail, detailLocation } from "./detailLink";

/** Load only when an inspection starts and keep filters in the panel's page shortcut.
 * @param props - Initial selection and the action to return one level.
 * @returns The related inspector with a link to its full page.
 */
export function DetailPanel({
    initial,
    onClose,
}: {
    readonly initial: Detail;
    readonly onClose: () => void;
}) {
    const [detail, setDetail] = useState(initial);
    const views = useQuery({
        queryKey: ["ui", "linked-detail"],
        queryFn: () => import("./LinkedDetail"),
        staleTime: Infinity,
        retry: false,
    });

    const View = views.data?.LinkedDetail;
    return (
        <InspectorPage
            value={
                <Link
                    {...detailLocation(detail)}
                    onClick={(event) => {
                        if (
                            !event.ctrlKey &&
                            !event.metaKey &&
                            !event.shiftKey &&
                            !event.altKey &&
                            event.button === 0
                        )
                            onClose();
                    }}
                    hashScrollIntoView={false}
                    title="Open full page"
                    aria-label="Open full page"
                    className="grid size-11 shrink-0 place-items-center rounded-lg text-primary-300 transition-colors hover:bg-primary-800 hover:text-primary-50 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                >
                    <ArrowUpRight size={20} aria-hidden="true" />
                </Link>
            }
        >
            {View ? (
                <View
                    onFilter={(change) => {
                        if (detail.kind === "logs")
                            setDetail({
                                ...detail,
                                filters: { ...detail.filters, ...change },
                            });
                    }}
                    detail={detail}
                    onClose={onClose}
                />
            ) : (
                <Inspector title="Details" onClose={onClose}>
                    {views.isError ? (
                        <RetryNotice query={views} />
                    ) : (
                        <LoadingState label="Opening details…" />
                    )}
                </Inspector>
            )}
        </InspectorPage>
    );
}
