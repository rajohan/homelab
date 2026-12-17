import { Inspector, InspectorPage, LoadingState, RetryNotice } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import type { Detail } from "./detailLink";
import { DetailPageLink } from "./DetailPageLink";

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
        <InspectorPage value={<DetailPageLink destination={detail} onClose={onClose} />}>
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
