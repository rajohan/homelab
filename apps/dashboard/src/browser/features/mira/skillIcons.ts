import type { MiraSkillId } from "@homelab/contracts/miraSkills";
import { GitPullRequest, ListTodo, type LucideIcon, Wrench } from "lucide-react";

export const SKILL_ICONS = {
    "task-tracking": ListTodo,
    github: GitPullRequest,
    "frontend-improvement": Wrench,
} satisfies Record<MiraSkillId, LucideIcon>;
