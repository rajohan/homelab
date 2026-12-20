import { AccountSettings } from "@homelab/ui/identity";

import { AutomationAccess } from "../features/automation/AutomationAccess";
import { AgentSettings } from "../features/mira/AgentSettings";
import { MiraComputers } from "../features/mira/MiraComputers";
import { SoundSettings } from "../features/notifications/SoundSettings";
import { IntegrationChecks } from "../features/operations/IntegrationChecks";
import { useIdentityClient } from "../identity/IdentityClientContext";

/**
 * Render account security settings within the authenticated dashboard.
 * @returns The component's rendered content for its current state.
 */
export function Settings() {
    const client = useIdentityClient();
    return (
        <AccountSettings
            client={client}
            extraSections={[
                { id: "agents", label: "Agents and models", content: <AgentSettings /> },
                { id: "sounds", label: "Sounds", content: <SoundSettings /> },
            ]}
        >
            <IntegrationChecks />
            <MiraComputers />
            <AutomationAccess />
        </AccountSettings>
    );
}
