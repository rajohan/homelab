import { PageHeader } from "@homelab/ui";
import { Files as FilesIcon } from "lucide-react";

import { FileLibrary } from "../features/mira/FileLibrary";

/**
 * Browse every file uploaded to Mira or made by its agents.
 * @returns The media library with its sources, types, layouts and viewer.
 */
export function Files() {
    return (
        <div>
            <PageHeader
                icon={FilesIcon}
                title="Files"
                description="Uploads and files from Mira, its agents, automations and tasks."
            />
            <FileLibrary />
        </div>
    );
}
