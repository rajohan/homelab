import {
    browserProfileSites,
    type MiraBrowserProfile,
} from "@homelab/contracts/miraBrowser";
import {
    Badge,
    BreakableName,
    EmptyState,
    IconButton,
    InventoryToolbar,
    QueryStatus,
    ScrollList,
    Select,
    SortControl,
    Timestamp,
    useInventorySort,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Globe, KeyRound, Network, Trash2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
import { choice } from "../operator/savedViews";
import { ViewSearch } from "../operator/ViewSearch";
import { BrowserProfileDelete } from "./BrowserProfileDelete";

function blockReason(profile: MiraBrowserProfile | undefined, failed: boolean) {
    if (failed)
        return "Could not verify this profile. Refresh the list before deleting saved sign-ins.";
    if (!profile || profile.state !== "active")
        return "This profile is no longer available.";
    if (profile.busy)
        return "This profile is in use. Wait for the session to finish before deleting its saved sign-ins.";
    return null;
}

/** Let the operator remove saved sign-ins; session/profile selection belongs to Mira.
 * @returns Existing owned profiles and explicit deletion, without a startup form.
 */
export function BrowserProfileControls() {
    const [search, setSearch] = useState("");
    const [filter, setFilter] = useState<"all" | "busy" | "home" | "public">("all");
    const [deleting, setDeleting] = useState<MiraBrowserProfile>();
    const profiles = useQuery({
        queryKey: ["operations", "mira", "browser-profiles"],
        queryFn: ({ signal }) => api.mira.browser.profiles.query(undefined, { signal }),
        refetchInterval: 5000,
        retry: false,
    });
    const remove = useOperation(
        (id: string, signal) => api.mira.browser.deleteProfile.mutate({ id }, { signal }),
        () => {
            setDeleting(undefined);
            void profiles.refetch();
        }
    );
    const term = search.trim().toLowerCase();
    const visible = (profiles.data ?? []).filter((row) => {
        if (filter === "busy" && !row.busy) return false;
        if (filter === "home" && !row.homeNetwork) return false;
        if (filter === "public" && row.homeNetwork) return false;
        return (
            !term ||
            [row.name, row.id, browserProfileSites(row.origins)].some((value) =>
                value.toLowerCase().includes(term)
            )
        );
    });
    const { ordered, control } = useInventorySort(visible, [
        {
            label: "Status",
            value: (row) => {
                if (row.state === "deleting") return 1;
                return row.busy ? 0 : 2;
            },
        },
        { label: "Website", value: (row) => browserProfileSites(row.origins) },
        { label: "Created", value: (row) => Date.parse(row.createdAt) },
    ]);
    return (
        <>
            <InventoryToolbar
                icon={KeyRound}
                title="Saved sign-ins"
                filter={
                    <Select
                        label="Browser profile filter"
                        options={[
                            { value: "all", label: "All profiles" },
                            { value: "busy", label: "In use" },
                            { value: "home", label: "Home network access" },
                            { value: "public", label: "Internet only" },
                        ]}
                        value={filter}
                        onChange={setFilter}
                    />
                }
                search={
                    <ViewSearch
                        views={{
                            section: "profiles",
                            order: control,
                            choices: {
                                access: choice(
                                    filter,
                                    ["all", "busy", "home", "public"],
                                    setFilter
                                ),
                            },
                        }}
                        label="Search browser profiles"
                        placeholder="Site or profile"
                        value={search}
                        onChange={setSearch}
                    />
                }
                order={<SortControl label="browser profiles" {...control} />}
            />
            <div className="space-y-3 p-4 empty:hidden sm:p-5">
                <QueryStatus
                    query={profiles}
                    label="Loading browser profiles…"
                    source="Saved sign-ins"
                />
                {profiles.isSuccess && ordered.length === 0 && (
                    <EmptyState
                        icon={KeyRound}
                        message={
                            profiles.data.length > 0
                                ? "No matching profiles."
                                : "No saved browser profiles."
                        }
                    />
                )}
            </div>
            <ScrollList
                framed
                className="rounded-none border-0 bg-transparent"
                label="Saved browser profiles"
                rows={ordered}
                getKey={(row) => row.id}
                renderItem={(profile) => {
                    const sites = browserProfileSites(profile.origins);
                    const Icon = profile.homeNetwork ? Network : Globe;
                    const blocked = blockReason(profile, profiles.isError);
                    return (
                        <div className="@container/profile grid min-w-0 grid-cols-[1.25rem_minmax(0,1fr)_auto] items-start gap-x-3 gap-y-2 p-4 text-sm sm:px-5">
                            <Icon
                                size={18}
                                className="mt-0.5 justify-self-center text-accent-300"
                                aria-hidden="true"
                            />
                            <div className="min-w-0 font-medium wrap-anywhere text-primary-100">
                                {(profile.origins.length > 1
                                    ? profile.origins
                                    : [sites]
                                ).map((site) => (
                                    <p key={site}>
                                        <BreakableName>{site}</BreakableName>
                                    </p>
                                ))}
                            </div>
                            <IconButton
                                className="-my-2 -me-2"
                                icon={Trash2}
                                variant="danger"
                                label={`Delete saved sign-ins for ${sites} · ${profile.id.slice(-8)}`}
                                title={blocked ?? "Delete saved sign-ins"}
                                disabled={!!blocked}
                                onClick={() => setDeleting(profile)}
                            />
                            <div className="col-span-full flex min-w-0 flex-wrap items-center gap-2 text-xs @min-[18rem]/profile:ps-8">
                                <Badge tone={profile.homeNetwork ? "info" : "neutral"}>
                                    {profile.homeNetwork
                                        ? "Internet and home network"
                                        : "Internet only"}
                                </Badge>
                                {profiles.isError && <Badge tone="warning">Stale</Badge>}
                                {!profiles.isError && profile.state === "deleting" && (
                                    <Badge>Deleting</Badge>
                                )}
                                {!profiles.isError &&
                                    profile.state === "active" &&
                                    profile.busy && <Badge tone="info">In use</Badge>}
                            </div>
                            <p className="col-span-full flex min-w-0 flex-wrap items-start gap-x-3 gap-y-1 text-xs wrap-anywhere text-primary-400 tabular-nums @min-[18rem]/profile:ps-8">
                                <span>
                                    {profile.name} · {profile.id.slice(-8)}
                                </span>
                                <span>
                                    Created <Timestamp value={profile.createdAt} />
                                </span>
                            </p>
                        </div>
                    );
                }}
            />
            {deleting && (
                <BrowserProfileDelete
                    profile={deleting}
                    blocked={blockReason(
                        profiles.data?.find((p) => p.id === deleting.id),
                        profiles.isError
                    )}
                    onConfirm={async () => {
                        await remove.mutateAsync(deleting.id);
                    }}
                    onClose={() => setDeleting(undefined)}
                />
            )}
        </>
    );
}
