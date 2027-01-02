import type {
    AutomationAccount,
    AutomationCredential,
} from "@homelab/contracts/operations";
import { type Capability, capabilityDetails } from "@homelab/contracts/permissions";
import {
    Badge,
    Button,
    EmptyState,
    FeedDisclosure,
    IconButton,
    Notice,
    OpenArrow,
    Timestamp,
} from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    ChevronRight,
    Fingerprint,
    KeyRound,
    KeySquare,
    Settings2,
    ShieldCheck,
    Unplug,
    UserRoundX,
} from "lucide-react";

import { useDetailLink } from "../../layout/detailLink";

const outcomes = {
    completed: "Completed",
    failed: "Failed",
    missingPermission: "Not granted",
    restricted: "Restricted",
} as const;

export type AutomationAction =
    | { kind: "rotate"; account: AutomationAccount }
    | { kind: "disable"; account: AutomationAccount }
    | { kind: "revoke"; account: AutomationAccount; credential: AutomationCredential };

function permissionLabel(code: string) {
    return Object.hasOwn(capabilityDetails, code)
        ? capabilityDetails[code as Capability].label
        : code;
}

/** Keep the account state separate from the lifespan of the issued tokens.
 * @param props - Account and non-secret token metadata from the same read, with guarded actions.
 * @returns A compact account row and an in-place permission and token inventory.
 */
export function AutomationAccountCard({
    account,
    credentials,
    onEdit,
    onAction,
    checkedAt,
    stale,
    expanded,
    onToggle,
}: {
    readonly account: AutomationAccount;
    readonly credentials: readonly AutomationCredential[];
    readonly onEdit: () => void;
    readonly onAction: (action: AutomationAction) => void;
    readonly checkedAt: number;
    readonly stale: boolean;
    readonly expanded: boolean;
    readonly onToggle: () => void;
}) {
    const detailLink = useDetailLink();
    const enabled = !account.disabledAt;
    const allowed = enabled && !stale;
    const expired = (token: AutomationCredential) =>
        !!token.expiresAt && Date.parse(token.expiresAt) <= checkedAt;
    const active = credentials.filter((t) => !t.revokedAt && !expired(t));
    const grants = account.capabilities;
    const full = active.length >= 5;
    let status = <Badge tone="positive">Active</Badge>;
    if (stale) status = <Badge tone="warning">Stale</Badge>;
    else if (!enabled) status = <Badge>Disabled</Badge>;
    else if (active.length === 0) status = <Badge tone="warning">No valid token</Badge>;
    const collapsible = grants.length > 6;
    const permissionList = () => (
        <ul
            className={`grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,17rem),1fr))] ${collapsible ? "border-t border-white/10" : "gap-2"}`}
        >
            {grants.map((code) => {
                const label = permissionLabel(code);
                return (
                    <li
                        key={code}
                        className={`min-w-0 space-y-1 px-3 py-2 text-sm wrap-anywhere ${collapsible ? "shadow-[0_1px] shadow-white/10" : "rounded-lg bg-surface-card"}`}
                    >
                        <span>{label}</span>
                        {label !== code && (
                            <code className="block text-xs text-primary-400">{code}</code>
                        )}
                    </li>
                );
            })}
        </ul>
    );
    return (
        <FeedDisclosure
            title={account.label}
            expanded={expanded}
            onToggle={onToggle}
            icon={<Fingerprint className="text-primary-400" />}
            status={status}
            detail={
                <span className="flex flex-wrap gap-x-3 text-xs leading-5 text-primary-400">
                    <span>
                        {grants.length}{" "}
                        {grants.length === 1 ? "permission" : "permissions"}
                    </span>
                    {enabled && !stale && active.length > 0 && (
                        <span>
                            {active.length}{" "}
                            {active.length === 1 ? "valid token" : "valid tokens"}
                        </span>
                    )}
                    {account.publisher && <span>Inventory · {account.publisher}</span>}
                    {!stale && active.some((token) => token.mira) && (
                        <span>Mira · Dashboard</span>
                    )}
                </span>
            }
        >
            {expanded && (
                <div className="space-y-3">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <h3 className="inline-flex items-center gap-2 text-sm font-semibold">
                            <ShieldCheck
                                aria-hidden="true"
                                size={16}
                                className="text-accent-300"
                            />
                            Permissions
                        </h3>
                        {enabled && (
                            <div className="flex items-center gap-1">
                                <IconButton
                                    icon={Settings2}
                                    label={`Edit permissions for ${account.label}`}
                                    disabled={!allowed}
                                    onClick={onEdit}
                                />
                                <IconButton
                                    icon={UserRoundX}
                                    variant="danger"
                                    label={`Disable account ${account.label}`}
                                    disabled={!allowed}
                                    onClick={() => onAction({ kind: "disable", account })}
                                />
                            </div>
                        )}
                    </div>
                    {collapsible ? (
                        <details className="group/access overflow-clip rounded-lg border border-white/10 bg-surface-card">
                            <summary className="flex min-h-11 cursor-pointer list-none items-center justify-between gap-2 px-3 py-2 text-sm font-medium text-primary-200 transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none [&::-webkit-details-marker]:hidden">
                                {grants.length} permissions
                                <ChevronRight
                                    aria-hidden="true"
                                    size={16}
                                    className="shrink-0 group-open/access:rotate-90 motion-safe:transition-transform"
                                />
                            </summary>
                            {permissionList()}
                        </details>
                    ) : (
                        permissionList()
                    )}
                    <div className="flex flex-wrap items-center justify-between gap-2 border-t border-white/10 pt-3">
                        <h3 className="inline-flex items-center gap-2 text-sm font-semibold">
                            <KeySquare
                                aria-hidden="true"
                                size={16}
                                className="text-accent-300"
                            />
                            Tokens
                        </h3>
                        {allowed && (
                            <Button
                                size="sm"
                                icon={KeyRound}
                                disabled={full}
                                aria-label={`Create token for ${account.label}`}
                                onClick={() => onAction({ kind: "rotate", account })}
                            >
                                Create token
                            </Button>
                        )}
                    </div>
                    {full && allowed && (
                        <Notice tone="warning">
                            This account has five valid tokens. Revoke an unused token
                            before creating another.
                        </Notice>
                    )}
                    {credentials.length === 0 ? (
                        <EmptyState message="No tokens recorded." />
                    ) : (
                        <ul className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,20rem),1fr))] gap-2">
                            {credentials.map((token) => {
                                const action = token.lastAction;
                                const ended = expired(token);
                                const canRevoke = allowed && !token.revokedAt;
                                let validity = <Badge tone="positive">Valid</Badge>;
                                if (stale) validity = <Badge tone="warning">Stale</Badge>;
                                else if (token.revokedAt)
                                    validity = <Badge>Revoked</Badge>;
                                else if (!enabled) validity = <Badge>Disabled</Badge>;
                                else if (ended)
                                    validity = <Badge tone="warning">Expired</Badge>;
                                return (
                                    <li
                                        key={token.id}
                                        className="flex min-w-0 flex-col gap-2 rounded-lg bg-surface-card p-3 text-xs wrap-anywhere"
                                    >
                                        <div className="flex min-h-11 items-center justify-between gap-2">
                                            <div className="flex flex-wrap items-center gap-1.5">
                                                {validity}
                                                {token.mira &&
                                                    enabled &&
                                                    !ended &&
                                                    !token.revokedAt &&
                                                    !stale && (
                                                        <Badge tone="info">Mira</Badge>
                                                    )}
                                            </div>
                                            {canRevoke && (
                                                <IconButton
                                                    icon={Unplug}
                                                    variant="danger"
                                                    label={`Revoke token ${token.prefix} for ${account.label}`}
                                                    onClick={() =>
                                                        onAction({
                                                            kind: "revoke",
                                                            account,
                                                            credential: token,
                                                        })
                                                    }
                                                />
                                            )}
                                        </div>
                                        <p className="text-primary-300">
                                            <span className="block text-primary-400">
                                                Token ID
                                            </span>
                                            <code className="select-all">
                                                {token.prefix}
                                            </code>
                                        </p>
                                        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-primary-300 [&>dt]:text-primary-400">
                                            <dt>Created</dt>
                                            <dd>
                                                <Timestamp value={token.createdAt} />
                                            </dd>
                                            <dt>Authenticated</dt>
                                            <dd>
                                                {token.lastUsedAt ? (
                                                    <Timestamp value={token.lastUsedAt} />
                                                ) : (
                                                    "Never"
                                                )}
                                            </dd>
                                            <dt>{ended ? "Expired" : "Expires"}</dt>
                                            <dd>
                                                {token.expiresAt ? (
                                                    <Timestamp value={token.expiresAt} />
                                                ) : (
                                                    "No expiry"
                                                )}
                                            </dd>
                                            {token.revokedAt && (
                                                <>
                                                    <dt>Revoked</dt>
                                                    <dd>
                                                        <Timestamp
                                                            value={token.revokedAt}
                                                        />
                                                    </dd>
                                                </>
                                            )}
                                        </dl>
                                        <div className="mt-auto space-y-1 border-t border-white/10 pt-2">
                                            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 text-primary-400">
                                                Last tool call
                                                {action && (
                                                    <Badge
                                                        tone={
                                                            action.result === "completed"
                                                                ? "positive"
                                                                : "warning"
                                                        }
                                                    >
                                                        {outcomes[action.result]}
                                                    </Badge>
                                                )}
                                            </div>
                                            {action ? (
                                                <>
                                                    <code className="block">
                                                        {action.operation}
                                                    </code>
                                                    <div className="flex min-h-6 flex-wrap items-center justify-between gap-x-2 text-primary-300">
                                                        <Timestamp value={action.at} />
                                                        {(action.agentRun ||
                                                            action.job) && (
                                                            <div className="ml-auto flex flex-wrap items-baseline gap-x-3">
                                                                {action.agentRun && (
                                                                    <Link
                                                                        {...detailLink({
                                                                            kind: "agent",
                                                                            id: action.agentRun,
                                                                        })}
                                                                        className="record-link inline-block py-1"
                                                                    >
                                                                        Agent run
                                                                        <OpenArrow />
                                                                    </Link>
                                                                )}
                                                                {action.job && (
                                                                    <Link
                                                                        {...detailLink({
                                                                            kind: "job",
                                                                            id: action.job,
                                                                        })}
                                                                        className="record-link inline-block py-1"
                                                                    >
                                                                        View job
                                                                        <OpenArrow />
                                                                    </Link>
                                                                )}
                                                            </div>
                                                        )}
                                                    </div>
                                                </>
                                            ) : (
                                                <span className="block text-primary-300">
                                                    None recorded
                                                </span>
                                            )}
                                        </div>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                    {credentials.length === 10 && (
                        <p className="text-xs text-primary-400">
                            Showing up to ten tokens, including all valid ones.
                        </p>
                    )}
                </div>
            )}
        </FeedDisclosure>
    );
}
