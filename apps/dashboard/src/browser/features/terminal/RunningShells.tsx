import { Badge, Button, SectionPanel } from "@homelab/ui";
import { History, SquareTerminal } from "lucide-react";

import type { TerminalCatalog } from "./terminalCatalogQuery";

type RunningShell = TerminalCatalog["sessions"][number];

/** Offer this sign-in's shells that are still running but not shown on this page.
 * @returns A compact list with a resume action for each shell.
 */
export function RunningShells({
    shells,
    disabled,
    onResume,
}: {
    readonly shells: readonly RunningShell[];
    readonly disabled: boolean;
    readonly onResume: (shell: RunningShell) => void;
}) {
    return (
        <SectionPanel
            title="Running shells"
            icon={History}
            description="A shell stays available for two minutes after its view disconnects."
            className="shrink-0"
        >
            <ul className="flex flex-wrap gap-2">
                {shells.map((shell) => (
                    <li
                        key={shell.id}
                        className="flex min-w-0 items-center gap-2 rounded-lg border border-primary-700 bg-primary-800 py-1 pr-1 pl-3 text-sm text-primary-100"
                    >
                        <SquareTerminal
                            size={14}
                            aria-hidden="true"
                            className="shrink-0 text-accent-300"
                        />
                        <span className="truncate">{shell.label}</span>
                        {shell.attached && <Badge tone="info">Open elsewhere</Badge>}
                        <Button
                            size="sm"
                            variant="secondary"
                            disabled={disabled}
                            onClick={() => onResume(shell)}
                        >
                            Resume
                        </Button>
                    </li>
                ))}
            </ul>
        </SectionPanel>
    );
}
