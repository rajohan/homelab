import type { EditorChange, EditorStatus } from "@homelab/contracts/miraComputers";
import { Badge, Button, FeedDisclosure, Switch } from "@homelab/ui";
import { Check, Package, X } from "lucide-react";

const labels = {
    managed: ["Managed", "positive"],
    installed: ["Installed", "neutral"],
    failed: ["Retrying", "danger"],
    unavailable: ["Not on Open VSX", "warning"],
    restricted: ["Check dependencies", "warning"],
    waiting: ["Queued", "info"],
} as const;

/** Put extensions awaiting an operator decision before the rest of the profile.
 * @param props - Saved Windows inventory, availability of actions and the confirmation handler.
 * @returns One disclosure with version-specific status and per-extension permission controls.
 */
export function EditorExtensions({
    status,
    disabled,
    onChange,
}: {
    status: EditorStatus;
    disabled: boolean;
    onChange: (change: EditorChange) => void;
}) {
    const { revision, extensions } = status;
    const count = extensions.filter((ext) => ext.allowed === null).length;
    const editable = !!status.computer && !!revision && !!status.appliedAt;
    return (
        <FeedDisclosure
            title="Extensions"
            flush={extensions.length > 0}
            icon={<Package />}
            status={
                count && editable ? (
                    <Badge tone="warning">{count} to review</Badge>
                ) : (
                    <Badge>{extensions.length}</Badge>
                )
            }
        >
            {extensions.length === 0 ? (
                <p className="text-sm text-primary-400">No extensions in this profile.</p>
            ) : (
                <ul className="@container/extensions max-h-[min(55dvh,32rem)] divide-y divide-white/8 overflow-y-auto overscroll-contain">
                    {extensions
                        .toSorted((a, b) => rank(a) - rank(b))
                        .map((ext) => {
                            const request = (allow: boolean) => {
                                if (revision)
                                    onChange({
                                        action: "extension",
                                        revision,
                                        extension: ext.id,
                                        allow,
                                    });
                            };
                            const [label, tone] =
                                ext.allowed === false
                                    ? (["Ignored", "neutral"] as const)
                                    : labels[ext.state ?? "waiting"];
                            const controls = editable && ext.allowed === null;
                            return (
                                <li
                                    key={ext.id}
                                    className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 p-3 sm:px-4"
                                >
                                    <div
                                        className={`min-w-0 space-y-1 ${controls ? "@max-[24rem]/extensions:col-span-full" : ""}`}
                                    >
                                        <span className="block text-sm font-medium wrap-anywhere">
                                            {ext.id}
                                        </span>
                                        <div className="flex flex-wrap items-center gap-2 text-xs wrap-anywhere text-primary-400">
                                            {ext.version}
                                            {editable && ext.allowed !== null && (
                                                <Badge tone={tone}>{label}</Badge>
                                            )}
                                        </div>
                                    </div>
                                    {editable &&
                                        (controls ? (
                                            <div className="grid grid-cols-2 gap-2 @max-[24rem]/extensions:col-span-full @max-[10rem]/extensions:grid-cols-1 @max-[13rem]/extensions:[&_svg]:hidden">
                                                <Button
                                                    variant="secondary"
                                                    icon={X}
                                                    size="sm"
                                                    disabled={disabled}
                                                    aria-label={`Ignore ${ext.id}`}
                                                    onClick={() => request(false)}
                                                >
                                                    Ignore
                                                </Button>
                                                <Button
                                                    variant="primary"
                                                    icon={Check}
                                                    size="sm"
                                                    disabled={disabled}
                                                    aria-label={`Approve ${ext.id}`}
                                                    onClick={() => request(true)}
                                                >
                                                    Approve
                                                </Button>
                                            </div>
                                        ) : (
                                            <Switch
                                                className="w-auto"
                                                hideLabel
                                                label={`Sync ${ext.id}`}
                                                checked={ext.allowed === true}
                                                disabled={disabled}
                                                onChange={request}
                                            />
                                        ))}
                                </li>
                            );
                        })}
                </ul>
            )}
        </FeedDisclosure>
    );
}

function rank(extension: EditorStatus["extensions"][number]) {
    if (extension.allowed === null) return 0;
    if (!extension.allowed) return 3;
    return extension.state === "installed" || extension.state === "managed" ? 2 : 1;
}
