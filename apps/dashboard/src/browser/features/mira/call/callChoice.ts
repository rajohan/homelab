import { checkProposalQuestionsInput } from "@homelab/contracts/generated/httpValidators";
import type { MiraProposal } from "@homelab/contracts/mira";

import { agreement } from "./callDecision";
import type { CallerTurn } from "./callTranscript";

function words(text: string) {
    return (
        text
            .toLowerCase()
            .normalize()
            .match(/[\p{L}\p{M}]+/gu)
            ?.join(" ") ?? ""
    );
}

/** Recover one explicit presentation preference when Live asked ahead of chat.
 * @param proposal - The first server-checked question for this call request.
 * @param original - What the caller actually asked, including the offered formats.
 * @param reply - A separate, already delegated answer to Live's spoken question.
 * @returns True only for the same named choices in all three utterances.
 */
export function sameChoice(
    proposal: MiraProposal,
    original: CallerTurn,
    reply: CallerTurn
) {
    if (
        proposal.tool !== "mira_request_user_input" ||
        proposal.decision ||
        !checkProposalQuestionsInput(proposal.input) ||
        proposal.input.questions.length !== 1 ||
        !reply.prompt ||
        reply.start <= original.end ||
        reply.prompt.start <= original.end ||
        !/^[\p{L}\p{M}]+(?: [\p{L}\p{M}]+){0,3}[.!]?$/u.test(reply.text) ||
        agreement(reply.text) !== undefined
    )
        return false;
    const item = proposal.input.questions[0];
    if (item.options?.length !== 2) return false;
    const names = item.options.map((option) =>
        words(option.split(/\s+[-–—]\s+|:\s+/u)[0]!)
    );
    if (
        new Set(names).size !== 2 ||
        names.some((x) => !x || agreement(x) !== undefined) ||
        !names.includes(words(reply.text))
    )
        return false;
    const scopes = [
        original.text,
        reply.prompt.text.split(/[.!?]/u).at(-2) ?? "",
        item.title,
    ].map((text) => " " + words(text) + " ");
    // The caller must have named both formats in order. No generated choice,
    // yes/no, numeric shortcut, permission or implied answer can qualify.
    return ["eller", "or"].some((or) =>
        scopes.every((scope) =>
            /^(?:svar|format|rapport|oppsummering|answer|response|reply|summary|report) /u.test(
                scope.split(" " + names.join(" " + or + " ") + " ")[1] ?? ""
            )
        )
    );
}
