import type { MiraProposal } from "@homelab/contracts/mira";

/** Interpret only a complete, unequivocal answer to the current approval.
 * @param text - A microphone transcript, never a model's summary or suggestion.
 * @returns True to allow once, false to decline, otherwise ask again.
 */
export function agreement(text: string) {
    const reply = text
        .toLowerCase()
        .replaceAll(/[.,!]/g, " ")
        .replaceAll(/\s+/g, " ")
        .trim();
    if (
        /^(?:ja(?: da)?(?: takk)?|greit|ok(?:ay)?|javisst|(?:ja )?det (?:er (?:helt )?greit|går fint)|yes(?: please)?|sure|absolutely)$/.test(
            reply
        )
    )
        return true;
    if (
        /^(?:ja |ok |greit )?(?:gjør det|kjør(?: på)?|sett i gang|bare gjør det|det (?:kan|får) du(?: godt)?|godkjenn(?: det)?|jeg godkjenner(?: det)?)(?: takk)?$/.test(
            reply
        )
    )
        return true;
    if (
        /^(?:(?:yes|okay|sure) )?(?:go ahead|do (?:it|that)|please do|approve(?: it)?|i approve)(?: please)?$/.test(
            reply
        )
    )
        return true;
    if (
        /^(?:nei(?: takk| stopp| ikke gjør det| avbryt)?|ikke gjør det|avbryt|avvis|stopp|no(?: thanks| thank you| cancel| stop)?|reject|cancel|stop|don't do it)$/.test(
            reply
        )
    )
        return false;
    return;
}

const terms = (s: string) => s.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];

// A yes belongs to a single request to proceed, not an offer to discuss it.
// Private actions must refer to the exact request visible on the screen.
/** Check that the spoken question asks for the pending action.
 * @param speech - Output following the acknowledgment of the active prompt.
 * @param proposal - The one immutable request shown to the caller.
 * @returns Whether a subsequent answer may be considered for this receipt.
 */
export function asksToProceed(speech: string, proposal: MiraProposal) {
    const review = proposal.decision;
    if (!review || speech.indexOf("?") !== speech.lastIndexOf("?")) return false;
    const intro = speech
        .toLowerCase()
        .replace(/\?\s*$/u, "")
        .trim();
    const question = intro.split(/[.!]\s+/u).at(-1) ?? "";
    if (
        !/(?:^|[\s,])(?:skal jeg|kan jeg|får jeg|godkjenner du|tillater du|(?:vil|ønsker) du (?:at jeg|å)|shall i|can i|may i|should i|do you (?:want me to|approve|allow)|would you like me to)(?:\s|$)/u.test(
            question
        ) ||
        /\b(?:ikke|aldri|never|not|cancel|avbryt\w*|avstå|avvise|droppe|stoppe|reject|skip|la være|eller|or|hvis|om du|if|unless|forklar\w*|explain|beskriv\w*|describe|vis\w* meg|gå gjennom|utsett\w*|gjenta\w*|vent\w*|wait|delay|postpone|repeat|review|read out)\b/u.test(
            question
        )
    )
        return false;
    const words = new Set(terms(question));
    const mentions = (scope: unknown) => {
        if (typeof scope !== "string" || !scope.trim()) return false;
        const parts = terms(scope);
        return parts.length > 0 && parts.every((part) => words.has(part));
    };
    switch (review.kind) {
        case "queue_restart": {
            return (
                mentions(proposal.input.host) &&
                mentions(proposal.input.label) &&
                /\b(?:restart\w*|omstart\w*|start\w* .*nytt)\b/u.test(question)
            );
        }
        case "queue_backup": {
            const target = review.group.split("/").at(-1);
            if (!mentions(target)) return false;
            const remove = /\b(?:fjern\w*|opphev\w*|remove|unprotect)\b/u.test(question);
            if (review.removesProtection)
                return (
                    remove &&
                    /\b(?:beskytt\w*|vern\w*|protection|unprotect)\b/u.test(question)
                );
            if (remove) return false;
            if (review.action === "Verify snapshot")
                return /\b(?:verify|check|sjekk\w*|kontroller\w*|verifiser\w*)\b/u.test(
                    question
                );
            if (review.action === "Protect snapshot")
                return /\b(?:protect|beskytt\w*)\b/u.test(question);
            return (
                review.basis &&
                /\b(?:back ?up|kopi\w*|sikkerhetskopi\w*|snapshot\w*)\b/u.test(
                    question
                ) &&
                (review.action === "Back up now" ||
                    /\b(?:protected|beskyttet)\b/u.test(question))
            );
        }
        case "organize_mail": {
            return /\b(?:mail\w*|melding\w*|message\w*|email\w*|post\w*)\b/u.test(
                question
            );
        }
        case "run_ssh": {
            if (
                !/\b(?:kjør\w*|utfør\w*|godkjenn\w*|tillat\w*|send(?:er?)?|run|execute|submit|approve|allow)\b/u.test(
                    question
                )
            )
                return false;
            if (proposal.tool === "mira_github_cli") return /\bgithub\b/u.test(question);
            return (
                mentions(proposal.input.target) &&
                /\b(?:kommando\w*|command\w*|terminal\w*|ssh|analyse\w*|analysis)\b/u.test(
                    question
                )
            );
        }
        case "run_action": {
            if (proposal.tool === "mira_mail_send" || proposal.tool === "mira_mail_reply")
                return (
                    /\b(?:send(?:er?)?|svar\w*|reply)\b/u.test(question) &&
                    /\b(?:mail\w*|post\w*|melding\w*|email\w*|message\w*)\b/u.test(
                        question
                    )
                );
            return (
                /\b(?:handlingen|action|forespørselen|request)\b/u.test(question) &&
                /\b(?:utfør\w*|start\w*|gjennomfør\w*|tillat\w*|godkjenn\w*|run|perform|start|allow|approve|execute)\b/u.test(
                    question
                )
            );
        }
        default: {
            return false;
        }
    }
}
