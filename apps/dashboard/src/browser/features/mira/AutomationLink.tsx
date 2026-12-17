import { Button } from "@homelab/ui";
import { useLocation, useNavigate } from "@tanstack/react-router";
import { Zap } from "lucide-react";

import type { Investigation } from "./automationSchedule";

/** Open matching investigations before suggesting a new rule.
 * @param props - Trigger to use by default and optional overrides by active section.
 * @returns A compact route action, or nothing on unrelated sections. */
export function AutomationLink({
    event,
    sections,
}: {
    readonly event?: Investigation;
    readonly sections?: Readonly<Record<string, Investigation | null>>;
}) {
    const section = useLocation({ select: (l) => l.hash });
    const navigate = useNavigate();
    const trigger =
        sections && Object.hasOwn(sections, section) ? sections[section] : event;
    if (!trigger) return null;
    return (
        <Button
            size="sm"
            variant="secondary"
            icon={Zap}
            aria-label="Automations"
            title="Automations"
            className="@max-[29rem]/page-header:size-10 @max-[29rem]/page-header:px-0"
            onClick={() =>
                void navigate({
                    to: "/mira-automations",
                    search: { trigger },
                    hash: "schedules",
                })
            }
        >
            <span className="@max-[29rem]/page-header:hidden">Automations</span>
        </Button>
    );
}
