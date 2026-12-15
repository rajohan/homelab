import {
    browserProfileSites,
    type MiraBrowserProfile,
} from "@homelab/contracts/miraBrowser";
import {
    Badge,
    BreakableName,
    CatalogRow,
    EmptyState,
    IconButton,
    QueryStatus,
    Timestamp,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Globe, Network, Trash2 } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { useOperation } from "../operations/useOperation";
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
    return (
        <>
            <QueryStatus query={profiles} label="Loading browser profiles…" />
            {profiles.isSuccess && profiles.data.length === 0 && (
                <EmptyState message="No saved browser profiles." />
            )}
            <ul className="divide-y divide-primary-700/70 empty:hidden">
                {profiles.data?.map((profile) => {
                    const sites = browserProfileSites(profile.origins);
                    let status: string | undefined;
                    if (profile.state === "deleting") status = "Deleting";
                    else if (profile.busy) status = "In use";
                    return (
                        <CatalogRow
                            key={profile.id}
                            icon={profile.homeNetwork ? Network : Globe}
                            title={
                                profile.origins.length > 1 ? (
                                    profile.origins.map((origin) => (
                                        <span
                                            key={origin}
                                            className="block text-sm leading-snug text-balance wrap-anywhere"
                                        >
                                            <BreakableName>{origin}</BreakableName>
                                        </span>
                                    ))
                                ) : (
                                    <BreakableName>{sites}</BreakableName>
                                )
                            }
                            status={status && <Badge tone="neutral">{status}</Badge>}
                            description={
                                <div className="space-y-1">
                                    <p className="text-primary-300">
                                        {profile.homeNetwork
                                            ? "Internet and home network"
                                            : "Internet"}
                                    </p>
                                    <p className="flex flex-wrap gap-x-2 text-xs leading-5">
                                        <span>
                                            {profile.name} · {profile.id.slice(-8)}
                                        </span>
                                        <span>
                                            Created{" "}
                                            <Timestamp value={profile.createdAt} />
                                        </span>
                                    </p>
                                </div>
                            }
                            menu={
                                <IconButton
                                    icon={Trash2}
                                    variant="danger"
                                    label={`Delete saved sign-ins for ${sites} · ${profile.id.slice(-8)}`}
                                    disabled={!!blockReason(profile, profiles.isError)}
                                    onClick={() => setDeleting(profile)}
                                />
                            }
                        />
                    );
                })}
            </ul>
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
