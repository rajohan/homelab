import {
    browserProfileSites,
    type MiraBrowserProfile,
} from "@homelab/contracts/miraBrowser";
import { ConfirmDialog, Notice, Timestamp } from "@homelab/ui";

/** Confirm which saved credentials will be cleared, even when profiles have the same name.
 * @returns A destructive action gated by the most recent profile status.
 */
export function BrowserProfileDelete({
    profile,
    blocked,
    onClose,
    onConfirm,
}: {
    readonly profile: MiraBrowserProfile;
    readonly blocked: string | null;
    readonly onClose: () => void;
    readonly onConfirm: () => Promise<void>;
}) {
    return (
        <ConfirmDialog
            title="Delete saved sign-ins"
            description="This removes the saved website sign-ins from this server profile. This cannot be undone."
            confirmLabel="Delete saved sign-ins"
            onConfirm={onConfirm}
            onClose={onClose}
            confirmDisabled={!!blocked}
        >
            <div className="space-y-1 rounded-xl bg-surface-empty p-3 text-sm wrap-anywhere">
                <p className="font-medium text-primary-100">
                    {profile.name} · {profile.id.slice(-8)}
                </p>
                <p className="text-primary-300">
                    {profile.homeNetwork ? "Internet and home network" : "Internet only"}{" "}
                    · Created <Timestamp value={profile.createdAt} />
                </p>
                <p className="text-primary-300">{browserProfileSites(profile.origins)}</p>
            </div>
            {blocked && <Notice tone="warning">{blocked}</Notice>}
        </ConfirmDialog>
    );
}
