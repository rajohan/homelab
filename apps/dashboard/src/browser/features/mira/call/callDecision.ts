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

// Match the action the caller actually heard, not words elsewhere in Mira's
// explanation. An offer to read an email before sending is never a send request.
function requestedAction(speech: string) {
    const intro = speech.trim().toLowerCase();
    if (!intro.endsWith("?") || intro.indexOf("?") !== intro.length - 1) return;
    const question =
        intro
            .slice(0, -1)
            .split(/[.!]\s+/u)
            .at(-1) ?? "";
    const match =
        /^(?:skal jeg|kan jeg|får jeg|(?:godkjenner|tillater) du at jeg|(?:vil|ønsker) du (?:at jeg|å)|shall i|can i|may i|should i|do you want me to|would you like me to)\s+(?:skal\s+)?(.+)$/u.exec(
            question
        );
    if (!match?.[1]) return;
    const action = terms(match[1]).join(" ");
    if (
        /\b(?:ikke|aldri|unntatt|never|not|don t|without|uten|eller|or|og|and|hvis|dersom|om du|if|unless|før|etter|before|after|instead|heller|bortsett|except|men|but|bare om)\b/u.test(
            action
        )
    )
        return;
    return action;
}

function mailAction(action: string, question: string) {
    if (!/\b(?:mail\w*|melding\w*|message\w*|email\w*|post\w*)\b/u.test(question))
        return false;
    switch (action) {
        case "Mark as read":
        case "Mark as unread":
        case "Mark as important": {
            if (!/^(?:mark|merk\w*|marker\w*) /u.test(question)) return false;
            const status = question
                .replace(/ (?:nå|now)$/u, "")
                .split(" ")
                .at(-1);
            if (action === "Mark as read") return status === "lest" || status === "read";
            if (action === "Mark as unread")
                return status === "ulest" || status === "unread";
            return status === "viktig" || status === "important";
        }
        case "Star": {
            return /^star |^(?:gi|gir|sett\w*|merk\w*) .*\bstjerne\b/u.test(question);
        }
        case "Remove star": {
            return /^(?:fjern\w*|remove) .*\b(?:stjerne\w*|star)\b|^unstar /u.test(
                question
            );
        }
        case "Remove importance": {
            return /^(?:fjern\w*|remove) .*\b(?:viktig\w*|importance|important)\b/u.test(
                question
            );
        }
        case "Archive": {
            return /^(?:arkiver\w*|archive) /u.test(question);
        }
        case "Move to Inbox": {
            return /^(?:flytt\w*|move) .* (?:til|to) (?:the )?(?:innboksen|inbox)\b/u.test(
                question
            );
        }
        case "Move to Trash": {
            return /^(?:flytt\w*|legg\w*|move|put) .* (?:til|i|to|in) (?:the )?(?:papirkurven|trash)\b/u.test(
                question
            );
        }
        case "Restore from Trash": {
            return /^(?:gjenopprett\w*|restore) /u.test(question);
        }
        default: {
            return false;
        }
    }
}

/** Check that the spoken question asks for the pending action.
 * @param speech - Output following the acknowledgment of the active prompt.
 * @param proposal - The one immutable request shown to the caller.
 * @returns Whether a subsequent answer may be considered for this receipt.
 */
export function asksToProceed(speech: string, proposal: MiraProposal) {
    const review = proposal.decision;
    const question = requestedAction(speech);
    if (!review || !question) return false;
    const mentions = (scope: unknown) => {
        if (typeof scope !== "string") return false;
        const phrase = terms(scope).join(" ");
        return phrase.length > 0 && ` ${question} `.includes(` ${phrase} `);
    };
    switch (review.kind) {
        case "queue_restart": {
            return (
                mentions(proposal.input.host) &&
                mentions(proposal.input.label) &&
                /^(?:restart\w* |start(?:e|er)? .* på nytt\b)/u.test(question)
            );
        }
        case "queue_backup": {
            if (!mentions(review.group.split("/").at(-1))) return false;
            if (review.removesProtection)
                return /^(?:unprotect |(?:fjern\w*|opphev\w*|remove) (?:the )?(?:beskyttelsen|vernet|protection)\b)/u.test(
                    question
                );
            if (review.action === "Verify snapshot")
                return /^(?:verify|check|sjekk\w*|kontroller\w*|verifiser\w*) /u.test(
                    question
                );
            if (review.action === "Protect snapshot")
                return /^(?:protect|beskytt\w*) /u.test(question);
            const protectedCopy = /\b(?:protected|beskyttet)\b/u.test(question);
            return (
                review.basis &&
                (review.action === "Back up now"
                    ? !protectedCopy
                    : review.action === "Create protected backup" && protectedCopy) &&
                /^(?:back up |sikkerhetskopier\w* |(?:ta|tar|lag\w*|opprett\w*|create|take) (?:en |a )?(?:ny |new )?(?:protected |beskyttet )?(?:backup|sikkerhetskopi|kopi|snapshot)\b)/u.test(
                    question
                )
            );
        }
        case "organize_mail": {
            return mailAction(review.action, question);
        }
        case "run_ssh": {
            if (
                !/^(?:kjør\w*|utfør\w*|godkjenn\w*|tillat\w*|send(?:er?)?|run|execute|submit|approve|allow) /u.test(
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
                    (/^send(?:er?)? /u.test(question) ||
                        (proposal.tool === "mira_mail_reply" &&
                            /^(?:svar\w*|reply) /u.test(question))) &&
                    /\b(?:mail\w*|post\w*|melding\w*|email\w*|message\w*)\b/u.test(
                        question
                    )
                );
            return (
                /\b(?:handlingen|action|forespørselen|request)\b/u.test(question) &&
                /^(?:utfør\w*|start\w*|gjennomfør\w*|tillat\w*|godkjenn\w*|run|perform|start|allow|approve|execute) /u.test(
                    question
                )
            );
        }
        default: {
            return false;
        }
    }
}
