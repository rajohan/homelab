import { AttentionSlot } from "../AttentionSlot";
import { useProposalAttention } from "../useRequestAttention";
import type { CallCardState } from "./callReply";

/** Show Chat's request panel when a call replaces the compact message list.
 * @returns The current request and its standard review dialog.
 */
export function CallCard({ card }: { readonly card: CallCardState }) {
    const { items, dialog } = useProposalAttention({ spoken: card });
    return (
        <div className="mira-call-card">
            <AttentionSlot items={items} />
            {dialog}
        </div>
    );
}
