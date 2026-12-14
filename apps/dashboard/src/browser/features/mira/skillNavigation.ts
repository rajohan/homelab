import type { MiraSkillSummary } from "@homelab/contracts/miraSkills";
import { createContext } from "react";

export const SkillNavigation = createContext<{
    file: string;
    files: MiraSkillSummary["files"];
    openFile: (path: string) => void;
} | null>(null);
