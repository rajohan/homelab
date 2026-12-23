import type { MiraAgent, MiraAgentColor, MiraAgentIcon } from "@homelab/contracts/mira";
import {
    Bot,
    Brain,
    Compass,
    FlaskConical,
    Hammer,
    type LucideIcon,
    Mail,
    PenLine,
    Rocket,
    Search,
    ShieldCheck,
    Sparkles,
    UserRound,
} from "lucide-react";

/** The colours of agent pictures, each dark enough to hold a white icon at WCAG AA. */
export const AGENT_COLORS: Readonly<
    Record<MiraAgentColor, { readonly label: string; readonly className: string }>
> = {
    red: { label: "Red", className: "bg-red-600" },
    amber: { label: "Amber", className: "bg-amber-700" },
    yellow: { label: "Yellow", className: "bg-yellow-700" },
    lime: { label: "Lime", className: "bg-lime-700" },
    green: { label: "Green", className: "bg-green-700" },
    teal: { label: "Teal", className: "bg-teal-700" },
    sky: { label: "Sky", className: "bg-sky-700" },
    indigo: { label: "Indigo", className: "bg-indigo-600" },
    purple: { label: "Purple", className: "bg-purple-600" },
    pink: { label: "Pink", className: "bg-pink-700" },
};

/** The symbols an agent picture can show. */
export const AGENT_ICONS: Readonly<
    Record<MiraAgentIcon, { readonly label: string; readonly icon: LucideIcon }>
> = {
    bot: { label: "Robot", icon: Bot },
    sparkles: { label: "Sparkles", icon: Sparkles },
    hammer: { label: "Hammer", icon: Hammer },
    search: { label: "Magnifier", icon: Search },
    "shield-check": { label: "Shield", icon: ShieldCheck },
    "pen-line": { label: "Pen", icon: PenLine },
    "flask-conical": { label: "Flask", icon: FlaskConical },
    compass: { label: "Compass", icon: Compass },
    rocket: { label: "Rocket", icon: Rocket },
    brain: { label: "Brain", icon: Brain },
    mail: { label: "Mail", icon: Mail },
};

/** Mira, who leads the agents. No agent record holds her, and her picture is her own. */
export const MIRA = {
    name: "Mira",
    title: "Team lead",
    className: "bg-accent-600",
    icon: Bot,
} as const;

/** Resolve the recorded agent name without attributing an unknown specialist to Mira.
 * @param name - The agent named on a task, progress entry or run.
 * @param profiles - The operator's available specialist profiles.
 * @returns Mira, the matching profile, or no match.
 */
export function namedAgent(
    name: string | null | undefined,
    profiles: readonly MiraAgent[] | undefined
) {
    return name === MIRA.name
        ? ("mira" as const)
        : profiles?.find((profile) => profile.name === name);
}

/** How the operator's own messages are signed: "You", the manager Mira's team works for,
 * with a neutral picture. */
export const OPERATOR = {
    name: "You",
    title: "Manager",
    className: "bg-primary-600",
    icon: UserRound,
} as const;

const colors = Object.keys(AGENT_COLORS) as MiraAgentColor[];
const icons = Object.keys(AGENT_ICONS) as MiraAgentIcon[];

/** What an agent picture is drawn from: the agent and the choices saved for it. */
export interface PicturedAgent {
    readonly id: string;
    readonly color?: MiraAgentColor | null | undefined;
    readonly icon?: MiraAgentIcon | null | undefined;
}

/**
 * 32-bit FNV-1a over the code points of a text: over its bytes for an ASCII text, such as
 * an agent's id.
 * @param text - The text to hash.
 * @returns The hash, from 0 to 2³² − 1.
 */
function fnv1a(text: string): number {
    let hash = 0x81_1c_9d_c5;
    for (const character of text) {
        hash ^= character.codePointAt(0) ?? 0;
        hash = Math.imul(hash, 0x01_00_01_93) >>> 0;
    }
    return hash;
}

/**
 * One entry of a list other than the given one, at random.
 * @param list - The entries to pick from.
 * @param except - The entry not to pick.
 * @returns Another entry.
 */
function another<T>(list: readonly T[], except: T): T {
    const others = list.filter((entry) => entry !== except);
    return others[Math.floor(Math.random() * others.length)]!;
}

/**
 * The colour and icon an agent shows: those chosen for it, and otherwise the automatic
 * ones, which FNV-1a over its id picks so the same agent always looks the same.
 * @param agent - The agent and its saved choices; none means automatic.
 * @returns The colour and icon to draw.
 */
export function agentPicture(agent: PicturedAgent): {
    readonly color: MiraAgentColor;
    readonly icon: MiraAgentIcon;
} {
    const hash = fnv1a(agent.id);
    return {
        color: agent.color ?? colors[hash % colors.length]!,
        icon: agent.icon ?? icons[Math.floor(hash / colors.length) % icons.length]!,
    };
}

/**
 * A random picture for "Generate new", different from the one shown now.
 * @param current - The colour and icon shown now.
 * @returns Another colour and icon.
 */
export function randomPicture(current: ReturnType<typeof agentPicture>): {
    readonly color: MiraAgentColor;
    readonly icon: MiraAgentIcon;
} {
    return { color: another(colors, current.color), icon: another(icons, current.icon) };
}
