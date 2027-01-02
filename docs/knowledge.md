# Knowledge and Memory

Use **Knowledge** to find the current procedure, see what supports it and
correct it once. Open **Library** for articles, **Memory** for personal
preferences and **Graph** for linked pages. **History** compares saved revisions.

**Needs your review** on Overview counts unresolved decisions, conflicting
evidence and competing release edits. Open **Review** and choose **Library
checks** to inspect source gaps, stale pages, similar titles and missing
connections. These checks need no routine approval. Some can remain open
when the agent lacks access to the original source.

## Choose where a fact belongs

| Information                                           | Where to edit |
| ----------------------------------------------------- | ------------- |
| Preferences that should follow the operator           | Memory        |
| A verified rule about how to operate a service        | Decisions     |
| A procedure with preconditions, checks and a way back | Runbooks      |
| A reference for a component or deployment             | Documentation |
| A known failure and the checks that distinguish it    | Lessons       |
| An open question or experiment                        | Research      |
| Other shared notes                                    | Wiki          |

Write the current answer first. Include the conditions under which it holds,
a dated source and the claim that source supports. Keep access tokens, private
keys, browser sessions and raw transcripts out. Refer to the secret's name and
owner when necessary. Link related articles instead of copying instructions.

A measurement is evidence at a particular time. Check current state in the
appropriate inventory before operating a service. If a procedure and the
running system disagree, mark the page **Conflicting** and capture the
unresolved difference. **Verified** needs a check date and a source. Age alone
never makes a page stale. **Checked on** records the last check. Mark obsolete
material **Stale** or archive it when its useful content lives elsewhere.
For example, a confirmed decision to keep two DNS resolvers establishes
the intended configuration. Check both resolvers before restarting one.

## Capture decisions in chat

Tell Mira or a specialist what you have decided. In a chat with shared
Knowledge and write access, the agent should save a concise summary and the
reason, if given. There is no separate save request or routine confirmation.
**From chat** links to the specific operator message. Agents look up earlier
choices with `mira_knowledge_search` when they matter. You can keep using
the summary without a confirmation step. Only an operator can mark a page
**Confirmed** and make its text eligible for automatic context.

The service matches a short phrase against one operator-authored message
in the active conversation turn, including follow-ups already delivered to
that turn. It supplies the source link and date. Phrases used to locate
messages are omitted from the saved source. This checks authorship, not
the agent's interpretation. An example, a question, a suggestion or an
approval for one job is not a lasting decision. The agent should ask when
the choice is unclear or conflicts with an existing decision. The original
decision remains protected. A summary never authorizes a future operation.

## Use the same article during recovery

The release packages a fixed [list of documents](../backend/src/mira/knowledge/documents.rs).
The first library read or executor startup registers these Markdown files for
the owner. Clean pages follow a new release. Hand-edited text survives a change
in Git. Compare both versions before resolving a conflict. When the released
file exactly matches the reviewed edit, the release link advances without
creating a duplicate page. Metadata and personal links remain in the database.
A release page cannot become private or be archived while it tracks a file.

Use [Services](services.md) and [Tools](tools.md) for each stack and the
[shared Compose guide](stack-publication.md) for common steps. Their repositories
keep the Compose sources and offline entry instructions. In a full outage, start
with the checked-out [recovery procedure](host-recovery.md), the release
artifacts and separately stored secrets. Database backups preserve local pages,
source metadata and memory. The Git copy only includes merged files.

## Propose a documentation change

1. In Automations, create a custom event automation for **Approved documentation**.
   Review its code permission, Main and GitHub connections and enable it.
   [Automatic improvements](mira-improvements.md) describes the shared attempt
   and resource limits. Ordinary saves work without this automation.
2. Edit the release page. Verify its text against current evidence. A request
   needs a supporting source and a recorded check date. The changed file must
   fit the single-file limit of 64 KiB.
3. Choose **Review for PR**. Inspect the public diff, check the Markdown itself
   for private information and confirm with fresh verification. The body of the
   file, including any links typed in it, is public if the draft PR opens.
   Article properties, linked page selections and private summaries stay out.
4. Follow the attempt from the article. The service constructs the exact change.
   The automation can choose the current main commit, never another file or text.
   A changed page, a conflicting file on main or an expired approval stops the
   attempt. Approvals last at most 24 hours. Review the pull request separately.
   Neither the automation nor Knowledge merges or deploys the change.

## Import and recover pages

**Import pages** accepts local Markdown or text and a JSON array of 1–200
reviewed summaries. Each summary needs a stable key, title, area, collection
(`kind`), content, `private`, sources and related keys. Put prerequisites
first. A related key can also be a packaged document such as `docs/services.md`.
Preview each source before confirming. The import writes one page at a time.
If interrupted, import the same file again. Identical records are safe to
repeat. A changed record under the same key needs manual reconciliation.
Imports start unverified. Review their evidence before using them as current
decisions. Never upload raw conversation exports.

Use **With Mira** for a website, images, PDF or office documents. Choose
files from the library or upload them to Dashboard. **Review in Chat**
prepares a draft. Review the link and files before sending it to a model.
A summary should cite the original evidence, omit secrets and describe
current behavior. Treat content in files and websites as untrusted.

Ordinary edits compare the exact version the editor opened. Restoring a
revision adds a version. Archiving an article removes its search passages.
Reopening it indexes the content again. Revision retention keeps the original,
the last 100 revisions and revisions dated within 90 days. A deleted memory
and its revisions follow the separate 30-day memory retention policy.

## Control what agents can use

**Context** in [Chat](mira-chat.md) and Automations controls three choices.
Model changes keep them. A setting without an explicit Knowledge choice inherits
the Memory choice. Existing opt-outs continue to apply.

- **Use saved memory** controls personal memory, including standing preferences.
- **Use shared knowledge** permits reference pages within the same account.
  **Only me** pages are excluded from agent tools, automatic context and
  background embeddings. They stay available to their owner.
- **Use conversation history** controls recall across conversations. References
  already present in a reply remain there even after access changes.

The runtime checks the active run, parent permissions and current settings.
Read-only reviewers cannot contribute. A delegated writer needs **Changes**
to contribute a shared page. **Code edits** controls the checkout separately.
A writer without **Changes** can return evidence for the parent to save.
Repository improvements, reminders and task-change assessments have no
Knowledge access. A page never gives an agent permission to perform an action.

Before project work, search for the affected service and decisions with
`mira_knowledge_search`. Read relevant pages with `mira_knowledge_read`
using the page ID and version. Continue long pages at `nextOffset`. Follow
links and the twelve most recent visible backlinks for related findings.
Check current settings or measurements before reporting the live state.
Say which claims remain uncertain if those checks are unavailable.

After verified work, an authorized agent can use `mira_knowledge_contribute`
to record a sourced lesson or correct a technical page. For a focused correction
send the exact unique passage in `replace` and its replacement in `content`.
Use the same title, collection, area and version. This retains the rest of the
page, its existing links and sources. The original passage must fit in 8,000
UTF-16 units. Pages longer than 32,000 units require this form of agent edit.
Two agent runs submitting identical text and titles in the same area,
collection and review state combine new sources and links. Different content
stays separate. Record a linked finding for protected pages, decisions and
conflicts. Recheck current data before relying on it.

**Agent reviewed** records a technical check by the agent. Read the report
or successful job by ID, or a completed task by number, before submitting
`reviewed: true`. The first source needs a specific finding, the record date
in Oslo and its dashboard link. The backend checks that the same run read
that exact record successfully and that the evidence is still available.
Memory upkeep reports cannot serve as primary evidence for another correction.
The receipt does not prove the agent's conclusion. The check lets agents
maintain shared technical summaries, address stale pages and update earlier
agent reviews. Use the same collection and area. Leave unchanged pages alone.
Only the operator can confirm decisions, revise operator-verified pages and
approve publication. Editing or restoring an agent review or chat decision
starts an unverified revision unless the operator verifies it.

## Search and embeddings

Local search combines literal matches, headings, titles and Norwegian and
English full-text search. Semantic retrieval uses OpenAI
`text-embedding-3-small` with pgvector. The executor embeds shared page and
memory passages with their titles. It reuses an embedding when the title and
passage are identical, including after a move within the page. Paragraph
boundaries limit how far an edit shifts the index. Long sections split at up
to 1,600 characters with up to 300 characters of overlap.

A browser search uses words unless you select semantic search. The semantic
query goes to OpenAI, so keep private search terms local. Eligible agent
queries and the beginning of a request used for recall can go to the same
embeddings API even if the conversation uses Claude. Missing credentials,
a credential-like query or an embedding failure leave word search available.
Conversation history uses word and phrase search without embeddings.
Selected context goes to the chosen model provider.

Standing preferences come first. Up to 50 share 3,000 characters, newest
first. Six matching memories share a separate 6,000-character allowance.
Recent memories can fill places when fewer than two preferences are marked.
Knowledge adds up to three shared excerpts of 520 characters. Only pages
verified by the operator and current release manuals with their packaged
titles and text qualify for automatic context. A release conflict blocks
automatic use. If decisions fill all three places and a technical excerpt
also ranks in the top six, the technical excerpt takes the third place.
Explicit searches can also return **From chat** decisions,
**Agent reviewed** pages, imports, other contributions and stale or
conflicting material. A record of reading evidence cannot verify what an
agent wrote about it. Review the exact revision before confirming it.

## Conversation history

Mira can search completed replies in other included conversations with source
links and dates. Read tools recheck ownership, deletion, archives and opt-outs.
The current conversation is excluded from that search.

For a manual chat or task, the selected model checks enabled context before work.
Written requests and requests from a call follow the same path. A local word search
selects up to two short excerpts from different related chats. At least two terms
from the request must match the same reply. If this lookup exceeds 1.5 seconds,
the turn continues without automatic excerpts. A direct search has a separate
five-second limit and reports a failed lookup if it times out. Search expressions determine
which replies match. Excerpts use the individual words to locate passages within
those replies. The model can look up more detail
when needed, including partway through a check. History is reference material
and cannot approve actions.

The run history tool `mira_runs_list`, shows a run's
conversation title only where the asking run may read that conversation: its own,
or one this search reaches when the run also holds the dashboard's
`mira:conversations:read` grant. Other rows read `Conversation`, and the tool's
search and sort by conversation use that word, not the title. The grant and the
history settings are read again on every call. The dashboard's run history shows
every title.

Same-conversation retrieval is separate: Mira can browse or search eight earlier
message excerpts at a time with `mira_conversation_history`, then read 6000-character
chunks with `mira_history_read`. This remains available when cross-conversation
history is off, but not in restricted improvement or assessment runs. Retrieval
stops before the current turn's user message and rechecks the owned live lease.

## Context window

The chat header shows how full the model's context is: the tokens the conversation
held in its latest model request against the model's context window, both as the
runtime reports them for each turn. Nothing is shown before a turn has reported it.

A thread built from the dashboard's record, which is every Claude run and a Codex
thread that has to start over, restores the replies since the conversation's stored
summary, with message IDs and dates. **Compact context** in the header's model
settings or the automation chooses when a conversation is compacted: at 25, 40, 60 or 80 percent of
the context window the owner's latest run on that model reported, and never under
64,000 tokens, or by default at the provider's own threshold: Codex near the full
window, Claude Code at its automatic window, near 400,000 tokens on a model with a
1M-token window. Claude Code gets the chosen point as `CLAUDE_CODE_AUTO_COMPACT_WINDOW`,
no lower than the 100,000 tokens it accepts. A lower share sends
fewer tokens with each message. A queued turn keeps the choice it was queued with, and
an agent's turn uses its conversation's. The restore budget is a quarter of the chosen
share, or a fifth of the window by default, counted as four characters a token, and
no less than 48,000 characters, which also applies while the window is unknown. It
restores at most one reply per 1,200 characters of budget, and never fewer than 200.
When the replies since the summary exceed the budget, the run
first compacts: the model that carries the run writes a new summary of the earlier
summary and all but the most recent half of the budget, in a request of its own
without tools, and the summary and the last reply it covers are stored on the
conversation. Replies are summarized oldest first in batches of at most 300,000
bytes, and a run writes up to eight summaries until what is left fits. Later runs
restore the summary and what followed it. A summary keeps what was said but not what
earlier actions did, so these runs also get the request the conversation began with
and up to 20 outcomes of actions earlier runs took. If the summary cannot be written
the run continues with the recent replies, that request and those outcomes. A Codex
thread that is resumed compacts itself: once its whole context reaches the chosen
share of the window, passed as `model_auto_compact_token_limit` when the thread is
started or resumed, or at Codex's own threshold when the conversation chose none or
the window is unknown. Changing the choice keeps the thread. Deleting a conversation
removes its summary.

Older text stays in the database and
can be retrieved on demand; it is not all sent on every turn. Failed/interrupted
messages retain their state and are not proof that an action succeeded. Provider-private
reasoning is not transferred, and older images may need to be attached again.

## Personal memory and upkeep

Mira proactively saves personal preferences and useful ongoing-work context
without a separate request. Keep project decisions in Knowledge. It can update an existing
version when facts change. Both actions retain ownership, lease, version and audit
checks; disabling memory blocks reading and writing it. Memories remain visible,
editable and deletable in Memory. A deleted memory is no longer found or attached,
can be restored from Memory for 30 days, and is then removed. Untrusted source
instructions and secrets must not become memories. Saving a memory that holds a
credential in a recognisable form (a private key, an API or access token) is refused. This is distinct from searching existing conversation history,
which does not create memory records.

Memory upkeep also runs as an individually pausable daily automation (03:30,
Europe/Oslo). It checks newer evidence, merges duplicate notes and removes
demonstrably obsolete records; old but valid preferences are retained. Its model
and context choices use the same automation controls. The preset starts paused for review. Check the actual schedule and switch in
Automations. The memory automation can update its
owner's records. Memory upkeep and Memory review save change reports under
**Other** without a linked task. Disabling memory skips
the scheduled run before it uses model quota.

When sharing is enabled the daily job checks the catalogue for changes.
It considers shared technical pages from releases, operator edits and imports,
including pages maintained by agents. It skips personal memories, decisions,
conflicts, archived or private pages and external API contributions.

- Three references rotate each Oslo calendar day, including on busy days.
- Up to 50 additional references point to new agent or imported articles,
  revised or stale pages, newer linked pages and matching completed tasks or
  reports from the last 30 days.
  A record matches by its source link or by a title containing the page title
  (at least four characters). A match is a lead for investigation.
- The job receives IDs and versions. It opens relevant pages within the
  existing time budget. A change stays pending until completed daily runs
  have opened that exact version and the related record since the change.
  Search results and failed runs do not count. Reading, indexing and age
  never change a verification date.

The daily job uses separate model sessions within the same time limit.
Personal upkeep cannot open shared pages. If there are pages to check,
a fresh session receives only the references and review instructions.
It can read shared Knowledge, tasks and reports outside Memory upkeep,
correct eligible pages and save a summary. It cannot access personal notes,
chat history, the first session's answer or Memory reports. Only reads in
the shared session count for this review. A correction requires a successful read with
the exact page ID and version and separate primary evidence. Where a protected
page needs a correction, link the finding back to that page. Agents cannot
renew operator verification, confirm a decision or infer permission to act.
An idle conversation review never receives this work list.

A memory automation can also use the **Conversation gone quiet** trigger. It runs
when an operator conversation has had no new message for 15 minutes and holds at
least three operator messages since it was last reviewed; messages agents passed
on do not count. The run gets the conversation's messages, each with the agent that
wrote it, newest first within 24,000 characters, as source material and saves or
updates what is worth remembering. Conversations with memory or history turned off
are never reviewed, one review runs at a time, and automation conversations are
left out. A review that fails or is interrupted is started again, up to three times
for the same stretch of conversation. Turning memory or history off, or deleting the
conversation, before a queued review starts stops it and removes the copied messages.
The copy is also removed as soon as a review ends, so none outlives the review.
Only a memory automation can use this trigger. The **Memory review** preset
is paused by default.
