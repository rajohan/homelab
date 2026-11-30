import type {
    MiraChatFileCursor,
    MiraChatFileEntry,
} from "@homelab/contracts/miraChatChanges";

import type { MiraContext } from "./context";

/** Page only recorded edits and immutable files already linked to this operator's conversation.
 * @param context - Authenticated operator and product connection.
 * @param conversationId - The chat being viewed.
 * @param before - Oldest visible entry when requesting another page.
 * @returns Newest entries first, plus a cursor only when older entries exist.
 */
export async function readChatFiles(
    context: MiraContext,
    conversationId: string,
    before?: MiraChatFileCursor
) {
    const rows = await context.client<(MiraChatFileEntry & MiraChatFileCursor)[]>`
        WITH chat AS (SELECT id,owner FROM mira_conversations WHERE id=${conversationId} AND owner=${context.owner} AND deleted_at IS NULL),
        linked AS (
            SELECT (t.file_change->>'patchId')::uuid AS id,'workspace'::text AS kind,t.id AS entry,t.file_change AS change,t.created_at AS edit_at
            FROM chat JOIN mira_runs r ON r.conversation_id=chat.id AND r.owner=chat.owner
            JOIN mira_tool_receipts t ON t.run_id=r.id AND t.tool='mira_workspace_edit' AND t.file_change IS NOT NULL
            UNION ALL
            SELECT (f->>'id')::uuid,'check',(f->>'id')::uuid,NULL,NULL FROM chat
            JOIN mira_daytona_jobs j ON j.conversation_id=chat.id AND j.owner=chat.owner
            CROSS JOIN LATERAL jsonb_array_elements(j.files) f
            UNION ALL
            SELECT f::uuid,'attachment',f::uuid,NULL,NULL FROM chat
            JOIN mira_messages m ON m.conversation_id=chat.id
            CROSS JOIN LATERAL jsonb_array_elements_text(m.attachment_ids) f
        ), entries AS (
            SELECT DISTINCT ON (l.entry) l.entry AS id,l.kind,l.change,coalesce(l.edit_at,a.created_at) AS created_at,
                CASE WHEN a.id IS NOT NULL THEN jsonb_build_object('id',a.id,'name',a.name,'bytes',a.bytes,'mediaType',a.media_type,'createdAt',a.created_at::text) END AS file
            FROM linked l LEFT JOIN mira_attachments a ON a.id=l.id AND a.owner=${context.owner} AND a.deleted_at IS NULL AND a.ready_at IS NOT NULL
            WHERE l.kind='workspace' OR a.id IS NOT NULL
            ORDER BY l.entry,l.kind DESC
        )
        SELECT id,kind,change,file,to_char(created_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "createdAt" FROM entries
        WHERE (${before?.id ?? null}::uuid IS NULL OR (created_at,id)<(${before?.createdAt ?? null}::timestamptz,${before?.id ?? null}::uuid))
        ORDER BY created_at DESC,id DESC LIMIT 31`;
    const page = rows.slice(0, 30);
    const last = page.at(-1);
    return {
        rows: page,
        nextCursor:
            rows.length > 30 && last ? { createdAt: last.createdAt, id: last.id } : null,
    };
}
