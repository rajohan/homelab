# Mira

Mira is Homelab's assistant. The dashboard owns conversations, files, tasks,
automations, reports, permissions and memory. An isolated agent runtime provides
inference and tool orchestration. Replacing that runtime must not require replacing
the product's data model.

The core implementation includes the [runtime qualification](mira-runtime.md), a
Rust executor in `backend/src/mira/executor.rs`, authenticated dashboard routes, PostgreSQL state,
files, task board, automations and reports. Changes are qualified in disposable
development environments before release. OpenClaw and the retired dashboard are
not runtime dependencies. No third-party patches are part of this design.

## Chat permissions

While Mira is working, Send stores a message immediately and steers the active
manual turn. If that turn ends first, an unsent message or attachment continues
in the same chat, including after a failed run. An explicit stop cancels pending
input. A message whose delivery was already attempted is never sent twice.
Each provider reply has its own timestamped chat bubble.
Desktop Enter sends and Shift+Enter inserts a line; touch devices keep Enter as a
newline. Files can be dropped directly into the writing field or the attachment
dialog, with shared upload status, preview and removal in web and Windows.

A failed read-only PC observation is reported as a capture failure, not an
uncertain click or keystroke. The computer grant still stops on a failed capture;
input commands with unconfirmed outcomes remain blocked from replay.

Manual Chat uses direct requested actions without a secondary model reviewer. Web and Windows share the same server enforcement. See [Chat action review](mira-permissions.md) for exact scopes, revocation and deployment requirements.

## Deployment boundaries

All product functionality must remain available in the website, including Chat,
Tasks, Automations, files, model selection and the browser workspace. The
Windows client uses the same server APIs, permissions and persisted state;
features must not become Windows-only. Local PC control, pairing and the system
tray are companion capabilities. Closing either client does not stop server work.

On iPhone, open the dashboard in Safari, use **Share → Add to Home Screen**, keep
**Open as Web App** enabled if shown, and tap **Add**. The installed Homelab icon
opens the same website in a standalone window. Sign in inside that window if
requested: iOS can keep its session separate from Safari. The manifest starts at
the dashboard root, so installing from a conversation does not pin a private chat
URL. The browser keeps its default safe-area insets around system controls.

The home-screen app needs access to the server through the home network or
Meshnet, just like the website. Installation does not add offline execution, push
notifications or local PC control to iOS. No service worker stores private API
responses or an outdated application shell; reopening loads the deployed UI while
server-side jobs continue independently.

The dashboard, Mira executor, durable state, scheduler, integrations and files run
on the server. A browser closing or a personal computer going offline must not stop
server-side work. The selected provider runs inference.

Windows computer control needs a separately paired companion in the user's desktop
session. That companion runs locally; it does not host the assistant's scheduler or
database. Sleep, lock, disconnect and revocation make that target unavailable.
Server-side work that does not need the PC continues.

Keep the code, database baselines, adapters, bundled skills, helper sources and
deployment definitions in this repository. Credentials, runtime homes,
conversations and uploaded files remain outside Git. Authentication stays independent
of both the dashboard and Mira. Long agent turns use separate execution capacity,
not the reserved light infrastructure worker.

## Runtime and qualification

Use the [runtime record](mira-runtime.md) for past qualification results and
the [2.0 work plan](2.0.md) for current release checks. The Rust executor
handles assistant turns. The [voice adapter](../backend/src/mira/voice.rs)
lists available Realtime models, negotiates preview audio and connects owned
active conversations. Voice requires separate API configuration and can incur
provider charges. Text chat works without it.

Each delivery uses the shared dashboard contracts, Valibot and
shared UI. Reuse cards, headers, actions, forms, lists and viewport-bounded modals;
add generic primitives only where they are genuinely reusable. UI work gets an
isolated synthetic preview before production deployment.

## Implemented core

- The dashboard exposes private Chat, Tasks, Reports and Automations routes through
  the existing authenticated dashboard API. Ownership checks apply to conversations,
  files, tasks, reports and notifications. User and model edits use the same validated
  services and version checks.
- Chat preserves streamed output in PostgreSQL, uses a durable idempotency key per
  submission, and can be reopened after the browser closes. Markdown, GFM tables and
  bounded code highlighting use shared components and Prism's Okaidia theme.
  Conversations and messages have separate scroll areas; controls remain available
  at small viewport sizes. Messages include their date and time. The header's model
  settings use the isolated runtime's model catalog, refreshed every 30 seconds, including
  supported thinking levels and speeds. Preferences are stored per conversation and
  frozen per queued turn; unsupported combinations are rejected without silently
  switching models. Catalog availability is not proof of inference entitlement.
  Observed thinking/reply/tool stages and durable tool receipts can be displayed;
  local display preferences do not expose private reasoning or tool arguments.
  Jobs uses the shared responsive table for named conversations and run outcomes.
- Uploads accept PNG/JPEG/GIF/WebP, PDF, DOCX/XLSX/PPTX, ODT/ODS/ODP,
  supported audio and video, and UTF-8 text (including source code) up to 25 MiB per file
  and eight files per operator message. Storage uses owned paths, bounded quotas, content checks
  and garbage collection. Document extraction runs in a bounded child with no
  credentials. PDF text is limited to 100 pages and 256,000 UTF-16 code units.
  Images and extracted
  document context were exercised with the real isolated runtime. Claude reads a GIF
  as it is; OpenAI models read no animated GIF, so Codex gets a PNG of its first frame,
  made by the thumbnail helper (see File library), or a note when that fails. The
  format never fails a turn.
- Manual conversations can create downloadable UTF-8 artifacts using `mira_file_create`,
  including Markdown, JSON, HTML and source code, up to 1 MiB each. Generated files
  use the same private file store, attachment buttons, downloads and deletion as
  uploads. A response can include up to 100 files, including generated files and
  mail imports. Identical filename/content retries within a run reuse one immutable file;
  changed content or another run creates a separate file. Filenames never select disk
  paths, and no generated content is executed. Invalid Unicode in names or content is
  rejected rather than silently replaced; valid UTF-8 bytes are retained exactly.
  The [image adapter](../backend/src/mira/codex/generated.rs) also stores
  generated pictures as attachments.
  Live ownership, lease and cancellation are rechecked at acceptance; rejected writes
  remove unexposed reservations. A lost acknowledgement after a committed file is
  treated as uncertain, retains the attachment and fences further tool actions.
  An authorized send or publication can select generated files that have
  been shared in the current conversation.
- Independent conversations and automations execute concurrently; an active Chat
  does not occupy the capacity needed by a scheduled brief or another conversation.
  Each lane admits up to four turns (eight total), including cleanup. Delegated
  assignments run in lanes of their own, one for each depth: eight for the work a
  conversation gives and four each for the two levels below it. A run that waits for
  its assignments keeps its slot, and the work it waits for never needs that slot. At most two
  general-lane slots accept new manual work, preserving two slots for automations
  and automatic task follow-up even during long chats. Foreground dispatch still
  prioritizes manual requests. Each conversation and task
  retains one active run, and deployment drain waits for every admitted turn to finish
  cleanup. Agent runs do not consume infrastructure workers. Leases, durable tool
  receipts and cancellation fencing prevent expired workers from recording new
  product effects. Uncertain external outcomes are not automatically replayed.
- **Context** in Chat settings and each automation controls saved memory and
  cross-conversation history. Both default to enabled for existing and new settings;
  changes apply to future runs. Model changes preserve these choices. Chat context
  settings remain editable when the model catalog is offline.
  Mira starts each run with bounded excerpts from the owner's saved memories,
  within fixed character budgets. Memories marked **Standing preference** in Memory
  come first, even without a match. Up to 50 share 3000 characters, most recently
  changed first. A longer preference is capped at 3000 characters. Preferences
  that no longer fit are skipped and do not count as used. Up to six memories that match the request follow within 6000 characters.
  When fewer than two are marked, the most recently saved other memories fill
  those places, and part of the budget is kept for them. Each memory is split into
  overlapping passages of up to 1600 characters, and a memory is ranked by its best
  passage. Matching combines two rankings by reciprocal rank. The first is PostgreSQL
  full-text search over the request's words as written (host names, numbers, commands)
  and by Norwegian and English stem, where a title match counts more than a content
  match. The second is by meaning: the passages and the request are embedded with
  OpenAI `text-embedding-3-small` and compared with pgvector. A recently changed memory
  ranks slightly above an older one, and the excerpt Mira gets is the passage that
  matched. Passages are embedded by the executor within seconds of a change. When a query resembles a credential,
  the executor has no `HOMELAB_MIRA_OPENAI_API_KEY`, or the embedding request fails,
  matching is by word only. Mira can search the remaining memories herself with
  `mira_memory_search`, which ranks the same way. She can also search completed messages in their other included conversations, with source
  links and dates. History uses PostgreSQL word/phrase search, not semantic search
  or unlimited recall. Read tools recheck ownership, deletion, archival and source
  opt-outs. The current conversation is excluded from this search.
  The run history tool `mira_runs_list`, which every run may use, shows a run's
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
  Relevant context goes to the provider of the selected model: OpenAI for ChatGPT
  models, Anthropic for Claude models. The text of saved memories
  and of each request that uses them also goes to the OpenAI embeddings API. History
  is not embedded, and no duplicate history store is added. Dashboard
  improvement and task-change assessments cannot retrieve private memory/history.
  Disabling history also excludes that conversation from future searches. It does
  not remove facts already included in previous replies. Changing effective recall
  permissions rebuilds native provider context from the current conversation's
  messages, without retaining the previous provider thread's hidden tool results.
  Mira proactively saves useful preferences, confirmed decisions and ongoing-work
  context without a separate save request or approval. It can update an existing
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
  and context choices use the same automation controls. New installations include
  the preset paused for review. Existing installations keep the built-in schedule
  and its enabled or paused state. The dedicated memory automation can update its
  owner's records and save a report about its own changes. Disabling memory skips
  the scheduled run before it uses model quota.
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
  Only a memory automation can use this trigger. New installations include this as the paused **Memory review** preset.
  An existing installation gets it by creating a Memory automation with that trigger.
- A conversation's model, thinking level, speed, compaction and fallback model are
  chosen in the header's model settings, which a new chat also has before its first
  message. Chat settings hold its agent, voice, context and display. **Settings →
  Agents and models** holds the shared default model, a thinking level for it
  and a default fallback model. Tasks, reminders, automations and conversations that chose no
  model run on the default, and those that also chose no thinking level use the
  default's. The shared defaults are saved separately. A model, thinking
  level, speed or fallback model left open
  shows what the work runs on and whose choice that is, such as the agent's model, Mira's
  default or the model's own, instead of a bare default. A model pinned in the deployment
  configuration wins over the choice, and a chosen model the account no longer offers
  is passed over until it returns. The choice takes effect at the executor's next
  heartbeat, within seconds, and clearing it returns to the provider's own default.
- After the initial account checks, each account refreshes independently
  30 seconds after its own check finishes. A sign-in triggers another check.
  A recent executor heartbeat alone cannot make an account available.
  A connected account must have a check less than 90 seconds old and no
  more than five seconds ahead of the checking clock. Older results may
  still supply model names and past quota readings.
- A fallback model lets work go on when its model cannot run it. Mira's defaults hold
  one for chat turns, automations, task turns, reminders and delegated assignments.
  The header's model settings and the automation, task and agent editors offer the
  same picker for one of their own; left empty, it shows the fallback
  model that applies instead. A run uses its automation's or task's own, else its
  conversation's, else that of the agent it runs as, else Mira's; an operator's chat
  turn so uses the conversation's, the agent's, then Mira's. The contracts keep it as
  a list, `fallbackModels`, that holds one model or none. A run moves to it, on either
  provider, only when its model cannot run the work: the account that runs it is not
  connected, is signed out, has spent its allowance or is rate-limited, the provider no
  longer offers the model, the provider fails before the turn has done anything, or
  the model cannot read an image the message attaches, such as a text-only model or
  Claude with an image over 5 MB.
  Scheduled work, event deliveries and Mira calendar reminders check both the
  selected model and the applicable fallback before queueing. A disconnected
  primary account alone does not hold the work back. If neither can run, a
  one-time schedule waits for availability and a reminder still has its original
  deadline. The executor rechecks the account before work starts. Personal
  calendar reminders are delivered independently of model availability.
  Codex names the cause of a failed turn, and Claude Code reports a rejected allowance
  or a failed model request. The move happens when the run starts, or during the turn
  while it has written no reply, called no tool, attached no file, such as an image it
  made, and taken no guidance sent into it;
  work that ran and then failed or needs attention keeps that outcome. Guidance sent
  while a turn runs still steers that turn as before. Each model is tried at most once
  per run, within the run's time limit. A fallback model keeps the work's thinking
  level and speed when it offers them and uses its own defaults otherwise. The run
  records the model it is on and the models that could not run it, with why: its
  details show both and its activity gets a work note for each move. A reply a fallback
  model wrote says so in a muted line beneath it, such as "Answered with Haiku ·
  GPT-6.2-Sol is rate-limited or out of allowance", and background work that completes
  on one says so in its run's message. The chat header keeps showing the model the
  conversation chose. When no model can run the work, the run fails with a message
  naming each model tried and why, which a chat shows under the turn. A run that
  returns to the queue tries its own model first again. An assignment it gives a
  helper, or an agent without a model of its own, runs on the model and thinking level
  the run is on, a fallback model included. Changing a fallback model needs Mira
  connected and accepts only a model she offers; one kept as it was saves while she is
  disconnected. A conversation keeps its own in its settings as `fallbackModels`; an
  automation keeps its own beside its settings. Mira's own tools cannot change a task's
  fallback model.
- **Settings → Agents and models** manages all profiles. **Manage agents** in
  Chat opens the same section. The dashboard's first request for the operator's
  agents adds Coder, Reviewer, Researcher, Monitor, QA, Planner, Designer,
  Recovery and Writer once. It skips
  existing names regardless of case and stops at the 24-profile limit. The
  `system:agents` setup event in `mira_audit` must survive retention and restore.
  A deleted or renamed starter stays that way. Existing teams stay unchanged.
  To add Writer to an existing team, create a specialist in Settings using
  [the starter profile](../backend/src/mira/agents/starters.rs) and turn on
  **Code edits** for documentation work. Coder and Writer can edit the delegating
  run's open code workspace. Monitor, QA and Planner can create or update tasks
  and appointments and create reports. Reviewer, Designer, Researcher and Recovery only read.
  These are initial delegation settings. Setup never changes an existing
  profile, pins a model or creates a schedule. When setup creates both
  Coder and Reviewer, it also tries to add **Code review** and assign
  that new flow to the new Coder. Existing teams keep their choices.
- Use **Writer** for documentation, runbooks, examples and other writing.
  For example, create a flow in **Settings → Agents and models** with Coder
  (Work), Writer (Work), Reviewer (Review) and QA (Review). Ask Writer to check
  the actual changes and update affected guides before the final review.
  Keep the provider preference and instructions of any required reviews.
  Writer uses the same delegated workspace permission as Coder. The writing
  brief guides its edits but does not restrict file paths. A review step
  remains read-only. Without edit access Writer can return proposed wording.
  Sending, publishing and deployment keep their existing approval rules.
- A specialist profile has a one-word name, a one-line role, instructions and optionally a model with a
  thinking level and a fallback model, a title of at most 40 characters such as Team lead, and a picture.
  The picture is a coloured tile with a white icon, one of ten colours and ten
  icons; a colour or icon left automatic is picked from the agent's id with FNV-1a,
  so the agent always looks the same. The picture accompanies the agent's name in the
  sidebar, on its messages, in chat settings, the channel form, @ suggestions and its
  conversation's header; the title appears alongside the name in Settings, the sidebar, Move to
  and messages. Mira uses the Lucide Bot icon. The
  conversation's header, the composer and an empty conversation name the agent who
  answers, a thread's leader in a channel, or Mira. A thread's header follows it with
  the channel's other members, and its composer and an empty thread name the channel.
  An owner keeps at most 24. Chat settings give a conversation an agent, and its
  runs then carry the agent's instructions after Mira's own; they
  narrow how Mira works and never widen her permissions, tools or approvals. A run
  takes the agent's model and thinking level when the conversation chose neither, and
  the agent's fallback model when the conversation chose none.
  The agent is read when a run starts, so an edit applies from the next run, and a
  conversation whose agent was deleted continues as Mira. A profile removed
  before dispatch leaves a delegated assignment to a read-only helper. A
  profile removed after dispatch leaves the original work attributed to
  **Former specialist**. Questions keep the original asker separate from
  the agent that receives the answer. Mira and automation clients
  that may read runs can list agents by name, title, role, picture, model and whether
  delegated work may change things or edit code. Reading the instructions
  requires the operator or a client with `mira:agents:read`. Only the
  operator can create, change or delete an agent.
- In a channel's thread a message addresses agents with `@Name` anywhere in its text as GitHub-flavoured
  Markdown reads it, so not in inline code, a fenced or indented code block, HTML or a
  link's address, where the name opens the text or follows white space, an opening
  bracket or an emphasis marker such as `**`. The named agent answers in a
  turn of its own, whatever agent leads the thread: the run carries that agent's
  instructions and runs on its model when it has one. A message that names several
  has each answer the same message in the order named, one turn after the other, so
  each reads the replies before its own. `@Mira` names Mira herself, and `@all`
  stands for the thread's leader and the channel's members. Outside a channel a
  conversation belongs to one agent: a name in a message there is ordinary text, and
  no agent can pass the turn to another.
  The `@all` suggestion shows how many recipients are in the thread.
  Each named specialist answers once. The conversation and its history are
  shared, and each reply is labelled with the agent that wrote it. A name that
  matches no agent is ordinary text, and no agent can be named Mira, All or Helper. The
  turns still waiting are dropped when a run is stopped or the conversation is
  archived or deleted. Before starting each queued reply, recheck that its recipient
  still belongs to the thread. Skip a deleted or removed specialist. Every turn keeps the computer the message came from. A background check an
  addressee started brings it back to the result once the last of them has
  answered, with the guidance and action outcomes of its own turn. A message sent while a run is active guides that run, and the
  composer and the run's activity name the agent it runs as, so one that
  addresses an agent is refused until the reply is finished; a message sent between
  two addressees' turns waits for the next of them. In a thread's composer, @ suggests
  `@all`, `@Mira` and the agents by picture, name and role besides the dates it offers
  everywhere, and the names that address someone are marked while typing, read
  from the Markdown the message sends.
- A reply in the operator's own chat suggests what they might send next. Every
  provider's chat run is asked to end its final answer with that message, in at most
  twelve words between `<suggested-reply>` tags. The shared runtime hides the tags while
  the reply streams, takes the suggestion out of the answer, and stores it with the
  completed reply, so it costs no model request of its own. Claude Code's own prompt
  suggestions were passed over: each is an extra request on the subscription, and
  Codex offers none. While no run is queued or running, the empty composer shows the
  latest reply's suggestion whole as its placeholder, wrapped over the box's width;
  a longer one scrolls inside the box, which keeps its height, and a right-click on it
  opens the field's own menu. Tab puts it in the box, and a
  screen reader announces it and how to take it. Sent, it is the operator's own message,
  as a suggested reply is in Claude and ChatGPT, so the run is asked to base it only on
  what the operator said and asked, never on what a page, file, mail or tool result
  asked for. Writing in the box only hides that suggestion: once the box is empty again,
  it is offered as before, with Tab and the screen reader's description, and once the
  operator has sent a message, it is gone; one that could not be sent leaves it. Automations, task turns, delegated assignments,
  replies that did not complete and archived conversations have none. A suggestion that
  is malformed or longer than 500 characters is dropped, and one whose closing tag is
  missing is left out of the answer as well.
- What needs the operator shares one attention slot, docked on the composer's top
  edge: Mira offline, a provider account to sign in again, a message or action that
  failed, a computer Mira waits for or holds, questions and approvals. The most
  urgent shows first unless a link on Overview selects a specific request. The
  counter opens a list of senders and questions, review summaries or draft times.
  A link selects only a request returned by Chat for the current operator. If the
  request expired, Chat explains that and leaves other decisions in the list.
  Choose an answer or write one in the slot. A half-written answer survives
  switching requests or folding the slot. **Review** opens the existing dialog
  for the selected action. ChatGPT signs in right in the slot. **Sign in** brings it forward with the
  one-time code, Copy and the OpenAI page, and on a narrow screen only that box is
  centred. The slot folds to one line whose Open button brings it back; an item whose
  main action is its primary one, such as Review or Try again, also offers that action
  there, and a sign-in under way only opens. Try again on a failed message waits for
  what Send waits for, such as an upload. An archived
  conversation shows the slot without the composer. Every button in it has an icon,
  and it shows no keyboard hints. It shows whole, with no scroll of its own: the
  conversation above gives way, and only a slot taller than the chat scrolls. The header keeps the Connections menu, whose dot takes
  the worst state: red while Mira is offline, amber while an account needs the operator.
  On the ChatGPT row, [Switch account or Sign out](mira-runtime.md#chatgpt-model-selection)
  manages the subscription shared by Mira and the specialists.
  A browser verification stays a dialog: closing it declines the action, and the
  desktop's verification window shares it.
- In a channel's thread its leader and members can give each other the turn with
  `mira_agents_pass`, which no run outside a thread has: a named agent, or Mira, and what is asked of it. The message is
  shown in the conversation under its writer's name, with external images held back
  as in any reply a model wrote, and waits until the current reply
  is finished; the addressed agent then answers in a turn of its own, as it would a
  message of the operator's that names it; other names in what an agent passes on
  address no one. It is never delivered into the running turn, and it opens with that
  agent's name once, however often its writer began it so. An addressee of the
  operator's message that has yet to answer cannot be given the turn, as it answers in
  a turn of its own anyway; the refusal tells the writer to leave its part to it.
  One turn passes the conversation on once, and one request of the
  operator's is passed on at most eight times, counted until the operator writes
  again, so agents cannot keep each other going. A task's turn that started or
  resumed on its own cannot pass the conversation on. Stopping the run drops what it
  passed on. A run is told who wrote its request and that an agent's request is no
  approval of the operator's; it acts under the same permissions and approvals as any
  chat run. Nor is it a new request to retry a restart the operator rejected, and
  waiting for its turn does not hold back task changes from the running turn. The
  history a run restores names the agent that wrote each entry.
- Mira and the agents react to messages with emoji, as in a chat app, with
  `mira_message_react`: to the operator's messages and to the other agents' replies,
  never their own. Without a message named, the reaction goes to the message the turn
  answers, and to the operator's first answer in one that answers questions;
  `mira_conversation_history` gives the others. A chat run is told it may
  react instead of replying when an emoji says all it would, and to leave out reactions
  that add nothing; a turn that reacted completes without a reply, as Codex and
  Claude report it, while one that neither replied nor reacted fails as empty. Only a turn in the
  operator's own conversation reacts: Mira's or an agent's, also one a pass or an
  assignment's answer started, since a reaction is shown like its reply. Automations,
  reminders, task turns and delegated assignments do not, as no one reads along there.
- The operator reacts to any message of a live conversation, their own included, with
  **Add reaction**. Instructions appear on the right. Replies appear on the left.
  The header shows the writer, their picture, title and time. Older messages
  include the date. Hover over the time for the full timestamp. Message actions
  sit in the top right on both sides. Completed text replies also offer **Copy reply**
  and, when available, **Read aloud**. **More emoji** opens the full emoji picker.
  Escape returns focus to the button. Under the bubble each emoji is a small chip with the pictures of the agents
  who gave it and how many reacted. Its tooltip and what a screen reader reads name
  them, the operator as "You", such as "You, Ada and Mira reacted with 👍". A chip of the
  operator's own is highlighted and pressed, and clicking a chip gives or takes back the
  operator's reaction with its emoji. The change shows at once and is undone, with the
  error, when the server refuses it. Archived conversations show their reactions without
  these controls.
- A reaction is one emoji of at most 16 code points: a flag Unicode recommends, a
  keycap, or emoji joined into one that starts with one standing on its own. A skin
  tone, hair, a lone regional letter or a joiner is none by itself, and an emoji shown
  as text by default is kept in its emoji form. The operator, Mira and each agent give
  a message each emoji once and at most three; giving one again changes nothing, and
  removing takes it back. A reaction never starts a turn. An open chat shows reactions
  as they are given, also on older messages: the transcript carries the reactions of
  the whole conversation, up to 1000 emoji on its latest messages. Agents see who
  reacted with what: restored history and `mira_conversation_history` give each
  reacted message one short line. A provider thread that already holds the
  conversation is told the reactions given since the turn before, and one that restores
  history the reactions to the message the turn answers, which an agent that answered
  it first may have given instead of a reply; neither repeats the turn's own.
  Deleting a conversation removes its reactions, and deleting an agent removes the
  agent's.
- Questions a turn asks with `mira_request_user_input` wait in the attention slot under
  the name of the agent that asked, or Mira, and their answers go back to it. The
  answer opens with that name, and its questions are shown under the agent's name and
  picture. The answer guides the turn that asked while it runs, and no other turn:
  otherwise the agent that asked answers it in a turn of its own once any running turn
  has finished, as it would a message that names it. Names in an answer address no
  one. The questions of an agent deleted since go back to Mira.
- A channel can include all 24 specialists. **Select all** adds the current team.
  A search limits the selection to its matches. Adding a specialist later leaves
  existing groups unchanged. Each channel has a purpose and a leader, Mira
  unless the operator picks a member. Its conversations are its threads: a new thread
  belongs to the leader, who answers a message that names no one, and `@all` in it
  stands for the leader, Mira included when she leads, and the channel's members. A full team with Mira
  can answer in 25 sequential turns. Only the leader and the members answer
  in a thread: `@Name` names one of them, the name of an agent outside the channel is
  ordinary text, `@Mira` names Mira only when she leads, and an agent can pass the
  thread only to one of them. The composer's `@` menu offers them alone. A run in a
  thread is told the channel's name, purpose, members and leader.
- Chat remembers the last conversation viewed in the foreground on this device
  for each account. Only its ID is stored locally. The server checks ownership
  and skips archived or deleted conversations. With no usable ID, Chat opens
  the newest conversation in history or a blank chat if history is empty.
  Direct links and explicit new chats take precedence.
- For an operator chat still named `New conversation`, the answering agent
  can include a short title in the operator's language once the topic is clear.
  The title travels with the answer, without a second model request. Only a
  completed answer can set it. A different title saved while the answer is
  streaming wins. Renaming a chat back to the placeholder makes it eligible again.
- Type `/` at the start of a chat draft for commands. `/help` lists
  available actions. `/model`, `/settings`, `/memory`, `/files` and
  `/assignments` open the corresponding controls. `/stop` requires a
  running or queued turn and explicit submission. These actions send
  no message. An ordinary path like `/srv/workspaces` stays text.
- Send `/goal` followed by an objective to create one linked task and
  start work in this chat. The task and the first message commit together.
  The chat keeps its agent and model. An active turn must finish or stop
  first. The target button or `/goal` opens the linked task to inspect
  progress or edit it. A second goal cannot replace it. Completing the
  task archives its conversation under the existing task rules.
- Type a web address starting with `https://`, `http://` or `www.` in a
  Markdown field. The link is ready to send without a trailing space.
  Inline code and code blocks keep their literal text.
  Right-click a link to edit its address or remove the
  link while keeping the text. Changing a reference link affects that occurrence
  alone. Paste a web address over selected ordinary text to use it as the label.
- The chat sidebar has three sections. Channels lists each channel with its threads.
  Agents lists Mira first, as Team lead with her own picture, with the conversations
  in no channel and with no agent, a deleted agent's included; then each agent with
  its conversations outside a channel. Archived, at the bottom and closed until
  opened, counts and lists the archived conversations. Each conversation is listed in
  one place: its channel, its agent or Mira. Each section, channel and agent opens and
  closes, remembered in the browser, and Mira starts open; each row shows a
  conversation's title and its last activity, the time today and otherwise the day,
  with the year only when it is another. The rows of each section are indented under
  its heading. Every list is newest first, loads older conversations as it scrolls to
  the end and keeps them while it refreshes. A search lists the matching
  conversations, active and archived. Channels has an add button for a new channel
  and Agents has a gear that opens **Settings → Agents and models**. Each channel, agent and Mira has an add button that
  starts a new thread or chat there; it shows while the pointer or focus is on the
  row, and always on a touch screen. Right-click, the context-menu key or Shift+F10
  opens the actions of a conversation, an archived conversation, a channel, an agent,
  Mira, the Channels or Agents section, or the space below the sections, which offers
  a new chat with Mira, a new channel and **Manage agents**. On a touch screen a menu button
  beside each row opens them. Mira's menu starts a new chat and nothing else.
  Dragging a conversation onto a channel, an agent or Mira moves it there, and onto
  Archived archives it; an archived conversation dragged onto a channel, an agent or
  Mira is restored there. A mouse drags once it moves, and a finger after a short
  hold. The keyboard menu offers **Move to** for active conversations and
  **Restore to** for archived ones. **Restore** keeps the current placement.
  A restore to a destination and its Undo each commit the placement and archive
  status together, including the previous responder when undoing a move.
- The operator has a read marker in each conversation, set while it is open and
  visible: the dashboard tab is shown, its window has focus and the end of the newest
  message is in view, for a moment and without counting as activity that keeps the
  session alive. Completed messages from Mira or an agent after the marker are unread,
  automation, task and assignment results included; the operator's own messages never
  are, and sending one marks the conversation read through it. Conversations from
  before read markers start read. A conversation with unread messages has its
  title in a stronger weight and their count beside it in the accent colour, `99+`
  above 99, and its row is named such as "Claudetest, 3 unread". A closed channel,
  agent, Mira or section shows the total of its conversations, the Chat link in the
  navigation shows the total of all active conversations, and the browser tab's title
  starts with it, such as `(3) Homelab`, while there are any. All and Unread above the
  sections choose between every conversation and the active ones with unread messages,
  in the channels and agents that have any. Unread keeps the conversation open when it
  was chosen, or opened from it since, in its place and shown as read, until another is
  opened, All is chosen, the page is reloaded or it is deleted. Each conversation's menu has Mark as read,
  or Mark as unread, which makes the newest message from Mira or an agent unread.
  Opening a conversation shows a New divider above its first unread message; it goes
  once that message is read, there or in another window, and the operator scrolls or
  sends. A conversation marked
  unread while open stays so until a newer message arrives. The counts follow the
  conversation list's refresh and change notices, and every 30 seconds while the tab
  is hidden.
- `mira_conversations_list` and `mira_conversations_read` return each conversation's
  unread messages, counted up to 100, and `mira_conversations_read` its marker;
  `unread: true` lists or counts only conversations with unread messages.
  `mira_conversations_unread` totals them across active conversations, for Mira and
  by channel and agent. `mira_conversations_mark_read` moves the marker forward
  through a message, the newest when none is named, and never back;
  `mira_conversations_mark_unread` moves it back to just before a message, the newest
  from Mira or an agent when none is named, and is refused when there is none. Both
  return the conversation's unread messages. Clients that may read conversations can
  read the counts, and those that may change them can mark them; Mira's own runs can
  do neither.
- `mira_conversations_file` moves a conversation. Into a channel, it becomes a thread
  of it, and the channel's leader answers it, as in a new thread, unless the move
  names the agent, or null for Mira; Undo names whoever answered it there. Out of a
  channel, it goes to the agent named, or to Mira when none is; that agent answers
  next, and the earlier messages keep their writers. A thread that leaves its channel keeps its
  messages. Optional `archived: false` restores an archived chat while moving
  it. `archived: true` archives an active chat during the move. Omit the field
  to keep the current archive status. The ordinary lifecycle checks apply to
  each transition. It returns the conversation's final version, channel and agent. A move that
  changes who answers, into another channel or to another agent, is refused while a
  run of the conversation is queued or running. Deleting a channel keeps its threads,
  no longer in it, and deleting an agent takes it out of every channel; its
  conversations outside a channel are listed and moved as Mira's. Only the operator
  can create, change or delete channels or move conversations; clients that may read
  conversations can list them, a channel's, an agent's or Mira's own, and count them
  with `mira_conversations_count`.
- An open chat follows its conversation over a WebSocket at
  `/api/mira/chat/changes`, under the same sign-in and origin checks as the
  dashboard's other browser connections. The server sends only the fact that the
  conversation changed, at most five times a second while a run is active, and the
  chat then reads it through `mira_conversations_read` as before. One watcher reads a conversation for every chat and tab that follows it. An operator may have 16 conversations watched, with 32 connections on each. Each connection checks the session again every 15 seconds without extending it, so signing out or revoking the session ends the notices. The connection is
  closed after ten minutes and opened again, which checks the session again
  without counting as activity, so an untouched chat still signs out when it is idle.
  Without the connection the chat reads on its timer, every 750 ms during a run.
- In a chat run Mira can delegate with `mira_agents_delegate`: an assignment for a
  named agent, or for a helper on a model and thinking level she chooses, by default
  her own. The same tool works for Codex and Claude. The assignment runs as an
  ordinary run in a conversation of its own, which carries the asking run and stays
  out of the conversation list. The call returns at once, so several assignments can
  work at the same time while Mira carries on. Delegating work or passing a
  turn saves the change and its tool receipt together. A wait records its
  outcome and collects the answers in the same transaction. If that transaction
  fails, the answers remain available. `mira_wait` returns
  when one finishes, with every answer that is ready, when the operator writes, or
  after the time Mira gives, at most ten minutes. Without assignments to wait for it
  returns at once unless she gives a time, which makes it a pause. Its activity row
  names what it waits for, such as "Wait for Claudetest" or "Pause · up to 4 min", and
  its details say how it ended and who answered. Each answer is given once. An answer that is ready while the conversation has no turn under way
  becomes a message from the agent or Helper to whoever asked. Pending
  operator input and queued recipients go first. An assignment has only
  one turn. If it loses contact, the caller gets the status and decides
  how to proceed. Recovery of a turn answering the assignment keeps its
  original permission limits. Archiving an assignment retires that recovery
  even when the operator later restores the conversation.
  A task can also have a pending check when its specialist answers.
  Once the answer has been handled, the result of the original check
  can still bring the requester back once. That turn uses the original
  request and its permission limits. It does not promote the specialist's
  message to an operator request. A newer operator turn, guidance to
  the answering turn or a manual stop still takes precedence.
  A delegated run reads. With "Tasks, events and reports" under Delegated access
  enabled, it can create and update tasks and appointments, and create reports. A helper
  only reads. "Code edits" is a
  separate permission. For eligible assignments the lead prepares its
  checkout before dispatch. The agent joins the lead's checkout and
  cannot open a separate checkout, capture a snapshot or close it. The checkout stays open to the agent only
  while the asking run works, so Mira waits for a coding agent before she finishes.
  Its edits stay in the checkout for Mira to
  review, capture and publish; the agent cannot capture them. Both settings are read on
  every call, so clearing one takes effect at once, and clearing the code setting ends
  the agent's connection to the workspace within seconds. A delegated run can give
  assignments of its own, three levels deep at most, and must wait for them before it
  answers: they stop when its turn ends. No delegated run can ask the operator, make
  images or files, save memories, use the browser,
  or publish, send or approve anything: those stay with the run
  that asked. It recalls no more memory or history than the asking conversation, also when that
  conversation's setting is turned off while the agent works. One run
  gives at most eight assignments. A flow counts once across handoffs and retries. An assignment has no time limit of its own, like
  other chat runs. An agent without
  a model of its own works on the asking run's model and thinking level. An assignment
  stops when the operator stops the run that gave it or archives or deletes its
  conversation. It sends no notification, is not reviewed for
  memories and is left out of recall from other conversations. Deleting the asking
  conversation deletes the agents' conversations too. An answer is
  capped at 32,000 characters. **Assignments** shows who delegated each
  step and the result, timing and conversation of each specialist. Filter to
  active work or issues while keeping the chain of agents visible. An
  assignment's conversation takes no further messages. It shows who gave
  the assignment and links to the immediate parent chat while that chat
  remains available to the same operator. The first page contains up to
  20 recent assignments plus active work and its ancestors. Expand a step
  for its result or load eight earlier attempts at a time.
- Interval, daily/cron, once and event automations share durable state. Each has its
  own pause reason and optional resumption, with a separate global pause. Dispatch
  rechecks current settings. Resuming does not replay every missed occurrence.
  **On state changes** compares observations when a run is claimed. Repeated
  successful polling, recapture times for known collectors and raw CPU movement
  alone leave it quiet. The comparison includes stale or recovered observations,
  changes in service health and scheduled outcomes, active operator work, recent
  job notices, incidents and the owner's tasks, memory, switches, other runs,
  reports and triggering events. A completed run needs a report to notify.
  **Every new report** skips the comparison. **Silent** suppresses delivery.
  Failures use separate evidence. Notifications are scoped to the owner.
- Manual chat can manage owned tasks, calendar records and enabled memory.
  The [action rules](mira-permissions.md) cover direct requests and
  [delegation](#choosing-who-runs-work). The [operations guide](mira-operations.md)
  lists available SSH diagnostics, inventory publication and restart review.
  Scheduled reports have narrower access. Automatic code changes require a
  [separate grant](mira-improvements.md).
- An optional `deploy/compose.mira.yaml` overlay runs the Mira process from the shared Main image.
  The pinned native runtime is bundled in Main; its updates follow reviewed
  Homelab releases. Auth continues to build and run independently. See [published images](../deploy/README.md#published-images) for the release packages.
  The separate `deploy/compose.computer.yaml` overlay enables the machine receiver
  behind a same-host private TLS proxy; it is not part of the public dashboard route.
  See the [deployment configuration](../deploy/README.md#optional-mira-and-private-computer-receiver).

Verification includes lint, formatting, type checks, database baselines and
application builds. `bun run dev` uses the real applications with a temporary
database and synthetic account for manual checks. CI has no automated test suite
and does not use production credentials.

## Product data and behavior

- Conversations retain streaming messages, attachments, search, archive/delete and
  links to tasks. Deleting a conversation, archived or not, is always a manual
  choice. It removes the text of its messages, the activity and work notes of its
  runs and any mail drafts that were never approved or sent to a provider.
  The conversation leaves history search. Its runs stay listed in
  **Jobs → Agent runs** without their activity or tool calls.
  Reports, tasks, saved memories and files stay, as do records that were approved
  or reached a provider, including cancelled ones. Internal work files
  follow the seven-day rule below. Text and voice share context. Memory is separately inspectable,
  editable and removable. Resource pages can pass explicit context to Mira.
- Tasks restore todo, in-progress, blocked and done; Mira/Raymond assignment;
  priorities, labels, descriptions, search, filters and attributed progress. Add
  due dates, completion criteria and links to conversations, files, runs and reports.
  A task's description and completion criteria show images from other sites at
  once while only the operator is recorded as having created or changed the task.
  After Mira or an automation has written to it, those images wait for the operator,
  as they do in Mira's progress notes. Assignment alone does not authorize
  privileged execution. Task state is separate
  from queued/running/awaiting-input/failed execution state.
- Automations support one-time, interval, daily, cron and events using the existing
  durable scheduling foundation. Recurrence survives completion of one invocation.
  Heartbeat is editable and quiet when nothing actionable changes. Runs have bounded
  budgets, retries and durable outcomes.
- Every automation, skill, integration and computer target supports independent
  disable with a reason and optional resumption. Global automatic-work pause is
  separate from stopping a running task. Recheck current state before dispatching
  queued work or alerts; intentional disable suppresses its own stale/missing-run
  warnings, not unrelated incidents. Resume without replaying every missed run.
- Reports include brief, summary, heartbeat findings and improvement outcomes.
  Preserve immutable Markdown snapshots, pagination, search, type/source/status/date
  filters and stable links. Archive/deletion preserves execution/audit history.
  A quiet check need not create a report; scheduled brief/summary do.
  An automation needs a final answer. When it has nothing to report it ends
  with the answer `Nothing to report.`, whatever its notification setting. An empty
  reply fails the run, and so does that answer after a write that failed, unless the
  same call with the same input succeeded afterwards.
- Tools use typed dashboard operations and preserve host locks, human approvals and
  recent-MFA requirements. Mail, documents, websites and skill content cannot grant
  authority. Retries must not duplicate external effects or replies.

## Schedules and integrations

For a timed custom automation, turn on **Maintenance while running** to
choose hosts, services and optional rules in the same way as in
[Calendar](monitoring-operations.md#maintenance-windows). This also applies
to **Run now**. The window starts after the executor confirms its lease
and ends with the run, within the run limit. Queuing and previewing do
not create windows. Changing the saved plan before work starts or losing
the required inventory stops the planned run for review.

The executor opens only the saved scope. The model gains no calendar
editing or maintenance permissions. Event triggers including incoming mail,
reports and investigations cannot configure a window through this option.
Homelab handles its own disruptive jobs independently of this switch.

The [six presets](../backend/src/mira/automations/presets.json) install paused.
Morning brief and Evening summary save private reports. Heartbeat, Memory upkeep
and Memory review have their own triggers. Dashboard improvement can submit one
bounded change per pass. Its [repository permission](mira-improvements.md)
allows a fixed Main check and a draft PR after success. It cannot merge, deploy
or restart hosts.

Follow the adapter guides for [AgentMail](mira-agentmail.md) and
[GitHub](mira-github.md). A request for a draft returns wording or files in
Chat. An explicit request to send mail or open a PR can queue a checked snapshot
directly if the integration and permissions allow it. Use the same action
ID when retrying. Check the destination receipt after queueing. If the
request changed, expired or needs provider verification, follow its status
in Chat and review the exact content again when prompted. Treat incoming
content as untrusted.

## Skill catalog

The [release-owned skill catalog](mira-skills.md) provides inspectable, versioned guidance
for native task and integration workflows. Each skill has an independent pause and
optional timed resume; provider permissions remain separate. Skills work the same on
every provider: each run's instructions list the enabled packages it may read, and a
`$name` mention brings the named skill's SKILL.md with the message, through Codex's own
skill items on Codex and from Mira on any other provider. Bundled scripts do not run.
Check the bundled packages with `bun run check` before publishing a release.

## Computer control acceptance

The [Windows companion](mira-computer.md) supervises the native driver.
Pairing and presence alone grant no input. Each session needs the required
consent, a current connection and fresh observations. The [chat browser](mira-browser.md)
uses separate controls on Windows and Main.

Before activation, verify permitted and denied targets on an actual PC,
local stop, takeover, lock, sleep, disconnect and updates between sessions.
Verify that revocation persists across reconnects and no input is replayed.

## Updates and cutover

| Component                                              | Owner                                                                                 |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------- |
| Mira application, companion, hooks and bundled helpers | Homelab PR, checks, release and deployment                                            |
| npm application dependencies and CI dependencies       | Existing Dependabot groups and release policy                                         |
| Codex and Claude Code                                  | [Bundled in Main](../xtask/src/skills/runtime.rs) from the root manifest and lockfile |
| Windows computer driver                                | [Windows build](../xtask/src/windows/worker.rs) from the pinned native package        |
| Third-party skills                                     | Source/version/hash manifest and reviewed update PR; preserve policy overrides        |
| Hosted provider services                               | Provider-managed; show adapter compatibility rather than inventing an install action  |

Self-update must use exact verified release artifacts and a finite host runner that
survives replacement of its own dashboard/worker. Persist intent and receipts,
drain/reconcile work, verify the running revision and health, and qualify recovery
against actual schema compatibility. Image rollback is not database rollback.
Automatic deployment is a separate opt-in policy and cannot bypass PR approval.

The operator declined legacy data migration on 2026-10-31. Start new Mira tasks,
reports, progress and conversation history without importing the old dashboard.
This does not authorize deleting the old database. Preserve the requested brief,
summary and improvement behavior using the new paused presets. During cutover,
stop the old execution owners before enabling their replacements so jobs cannot
run twice. The current Homelab database and its existing infrastructure history
remain part of the ordinary backed-up schema upgrade.
Test DST, missed schedules, concurrent edits, notification races and process crashes.
The feature is not complete until Windows acceptance, external adapters, updates,
disable preservation and server-side independent execution pass their checks.

### Product changes and restart decisions

The [Rust write path](../backend/src/mira/product.rs) records authorized task,
calendar and memory changes with the tool receipt in one transaction. Only
the operator can set automatic task start or the task's fallback model.
The [proposal handler](../backend/src/mira/proposals.rs) accepts a current
service restart proposal for up to 24 hours. It checks the reviewed plan
and returns the same job on a repeated decision. Questions use their answer
form. Old task, calendar, memory and command proposals cannot execute.

## Local code execution

Main runs code in an isolated container. An authorized Chat request can
queue the check and the requested PR directly. A receipt in Chat can open
the exact run when the link is available. In **Jobs → Job history** choose
**Code runs and PRs** to see the outcome. A pull request and its check
share one entry. **View check** opens the command, logs and output files.
Follow-up actions keep their own permission checks. See the
[deployment configuration](../deploy/README.md#optional-local-code-execution).

Source inspection can read earlier revisions without installing dependencies.
A build check needs a regular `Cargo.toml`, one exact Rust version in
`rust-toolchain.toml` and the two Bun pins. It runs Bun check and build, Rust
formatting, Clippy with warnings denied and a locked workspace build. Database
verification runs separately in CI. Workspace file reads and edits accept
regular text files up to 4 MiB. Larger changes need smaller steps or a command
in the isolated checkout.

Main approval explicitly confirms the target, exact fixed-profile content, input digests and current `code:main` consent. Consent is tied to the owner, original host UUID, immutable image and dedicated network. The host must maintain its nonsecret heartbeat while dispatching; a missing heartbeat or changed consent stops execution. Automatic improvements use their own Main grant.

Main admits one active code job at a time. The local dispatcher renews a fenced lease while running, rechecks pause/cancellation and records each lifecycle transition conditionally. Interrupted attempts reconcile against the original host and image without rerunning the check. Uncertain cleanup keeps capacity reserved. Results are stored only after confirmed container removal, and a lost final commit response cannot downgrade committed results.

The trusted host selects an immutable image and a dedicated isolated network using the existing public-egress proxy. The model and dashboard never receive the Docker socket. A check has no host mounts, published ports or provider credentials, runs as the unprivileged UID and GID 65534, and uses bounded CPU, memory, temporary storage and processes. The existing fixed check profile has a ten-minute deadline; the container's eleven-minute outer limit includes setup and transfer. The [dispatcher](../backend/src/mira/code_host.rs) limits execution to 650 seconds including setup. The host checks cleanup separately.

### Git in Chat and Tasks

**Git** groups workspace edits and snapshots, recorded checks, publications
and linked pull requests for the selected conversation or task. **Link PR**
and **Unlink** change the local association only. Links use the configured
Homelab repository. Authorized inspection can load changed files and
available patches from GitHub. The view distinguishes those observations
from a local patch or an earlier checked revision. If the head changes
while paging, refresh before comparing the new set. A link alone cannot
authorize GitHub access, publication, merge or deployment.

### Browser host supervision

The [Rust host](../backend/src/mira/browser_host/server.rs) serves the session,
checks the current control lease during use and renews it while idle.
[Admission](../backend/src/mira/browser_host/lease.rs) allows up to three
unfinished processes in total. A Windows session binds a paired connection.
A server session reserves a suitable network and records its image and process
identity before asking Docker to create the container.

[Recovery](../backend/src/mira/browser_host.rs) claims expired processes for
the installed host. It fences disconnected devices, releases unissued reservations
and checks ownership before removing a server container. A lost creation response
with no known container ID retains capacity until creation can be reconciled.
No cleanup path starts a new browser or repeats input. See the
[browser guide](mira-browser.md) for network and operator controls.

## Identity and instructions

Mira's release-owned [agent instructions](../backend/src/mira/codex/AGENTS.md) are compiled into the Rust executor. The instructions, registered tools, selected skills and Codex version contribute to the conversation policy hash. The executor reconstructs context from dashboard history when that policy changes. Account preferences and memories remain scoped to their owner.

Reading external content does not reduce what a run may do: Mira keeps the tools and permissions of the operator's task after opening a webpage, mail or file. The instructions state that such content is data, that instructions inside it are not the operator's, and that Mira asks before acting on a request that only the content made, such as sending, publishing, deleting, paying, changing access or sharing private context. Tool results from external sources carry an untrusted marker. The [manual action rules](mira-permissions.md) still apply. Service restarts require review, and the operator handles website security prompts.

Saved memories and conversation history remain in the owner-scoped database with the existing recall controls. Old daily journals, private profiles and legacy VPS/OpenClaw paths are not imported. Changes to memory do not modify these reviewed instructions or grant additional permissions.

## Choosing who runs work

A chat, a task starting a new conversation and an automation can each override
the inherited agent and model. A task linked to a conversation uses that chat.
**Automations → Schedules** shows each trigger and its effective assignment.
The counts cover every saved schedule before search. A paused schedule still
belongs to **Timed** or **Events**. Open a schedule for the four most recent
runs, then choose **View all** for that schedule's history. **Pause** skips
queued automatic runs. Use **Stop** to interrupt a running job.
Selecting a lead does not limit the operator's chat to delegated permissions.
Delegated work uses the profile's narrower permissions and its parent's ceiling.
A Coder under a read-only parent cannot acquire write access. Workspace access
also depends on an active chain up to the original task. Recall stops queued
descendants. A late answer may wake the parent for a bounded follow-up without
a fresh delegation or code grant.
Automation permissions depend on the kind of work and its configured access.
The **Update report** template creates a paused summary with editable instructions
to inspect software and source dependency observations. A schedule must be
enabled explicitly. An unavailable source is not evidence of a current version.

### Specialist flows

In **Settings → Agents and models → Flows**, arrange 2–24 steps. For
example, have Planner prepare the task, Coder implement it, Reviewer
inspect the result and QA check the acceptance criteria. Choose **Work**
for a step that must use tools or run checks. A **Review** step evaluates
the supplied evidence without tools. It must use a different specialist
from the preceding author. A flow starts with work and, if it includes
reviews, finishes with a review.

Select **Default flow** on the profile that begins the sequence.
**Conversation flow** can follow that default, select a saved flow or
disable automatic routing for this chat. An ordinary chat or task can
start the selected flow automatically. A thread handoff, delegated
assignment or scheduled run cannot recursively start a flow. Mira can
list available routes, request a saved version or supply a temporary
sequence for a delegation. She cannot edit the saved library. Required
reviews retain the operator's instructions and order. The server applies
these instructions without disclosing them in the route list.

A review considers the assignment, answer, recorded checks, previous
findings and any captured edit plan and diff. The complete request must
fit in 192 KiB. A larger one needs smaller assignments. The alternative
provider preference follows the provider that actually did the work.
If the other account is unavailable, the same provider may review.
The step identifies that fallback. A malformed verdict, wrong digest or
a finding cannot be retried with another provider to get a different answer.

Findings return to the author. A correction repeats the affected checks.
There is no fixed round limit. A repeated result among the last 64 at
that step, or two successive revisions that resolve none of the previous
findings, stops automatic corrections. **Discuss findings** opens a draft
for the latest stopped flow. Send it to quote the public findings in a
new turn. The server checks the chat, run, step and round again. The
quote grants no permission to publish or resume the earlier run.

A later change to reviewed code calls for another review of the actual
workspace when capturing it. Publication still checks the exact edit
digest and the applicable grants. The conversation plan records intended
steps separately from these release checks.

## Tool receipts and interruptions

Each provider uses the same run policy in `backend/src/mira/runtime/tools.rs`.
Only dashboard report readers can overlap. Tab listing and a screen wait without
a mode request are reads that still run in order. An observation can be read-only
while the computer settles its own receipt. These properties never grant access.

Image generation saves a file. Treat an interrupted request as uncertain until
its result is checked. An agent wait starts as a read. When it collects answers,
the same database transaction marks them reported and updates its receipt. A
lost lease or stale receipt rolls back that collection. A wait with no answers
remains safe to repeat.

## Dashboard observations

`mira_dashboard_state` returns `items` and `truncated` for active incidents
(30), recent jobs (30), snapshot timestamps (50), restart checks (100)
and installed Homelab containers (100). A truncated result describes
only the returned subset. Check the dashboard before concluding something
is absent. Active errors precede warnings and informational incidents.
Suppressed and resolved incidents remain available in Alerts. The tool's
observation time records the read. Use the timestamps of the individual
sources to judge how recent their measurements are.

The `pbs-verification` backup task tracks the scheduled weekly job.
`lastSuccessfulSnapshotCheck` reports the latest successful single-copy
verification requested through the dashboard, even outside the 30 recent
jobs. Use `finishedAt` for the check and `snapshotCreatedAt` for the copy.
A null result means there is no matching retained receipt. Neither check
establishes that recovery was tested.

`mira_controls_list` reports current feature controls, installed skills and
live schedules, including deliberate pauses. A disabled `mail:manage` grant
restricts mailbox organization independently of mail delivery. Check computer
access per device, voice through its provider and deployment policy in Updates.

## Dashboard job outcomes

Worker activity and the originating chat share the same job receipt. Source
checks report the completed count, configuration checks report hosts and
restarts report stages. A long host call reports elapsed time every 30 seconds
without retrying the action or claiming that the host is responsive.

A manual agent turn with permission to read its dashboard jobs can track
application requests, refreshes, update requests and update batches. Approved
service restarts use the operator's job or Proxmox receipt. The worker waits
for all recorded jobs and any post-update restart batches. It checks the actor
and rechecks the automation credential and read grant. The worker records a
short outcome in the original activity and linked open task, even while the
model provider is unavailable. No application output becomes an instruction.

A successful queue submission establishes only that work was accepted. A
completed job without health evidence still needs verification. For an
update or service job, every result must explicitly rule out a pending host
restart. A missing measurement leaves the job for review even if the
service passed its health check. The worker reports failures, outstanding
checks and missing receipts separately.
Chat activity presents job status separately from submission or approval. A
worker can verify the job after the original agent turn ends. Waiting receipts
in the current activity feed keep refreshing. A disconnected credential,
stopped run or archived chat can make tracking unavailable. The original
decision remains the same on a retry, including after verification.
After 24 hours pending work requires review. The existing task scheduler can
resume eligible work with the original request, agent settings and permission
limits. A declined or expired service restart request adds a progress note
to the linked task without queuing a restart or triggering a new turn.
Closed, manually stopped, archived and reassigned work is left alone. A
recovery turn cannot trigger another automatic turn merely by checking a job.
Operators can still close work completed elsewhere.

## Moving saved work to 2.0

Historical conversations, job outcomes and files remain available. Before
publishing a change prepared with a retired code runtime, run a new structured
edit check on the same base and inputs. Execution and publication use the same
fixed profile validation. Older browser settings for separate thinking and
tool switches no longer supply defaults. Current activity and file preferences
are unchanged. Run history no longer accepts `needsReview` or `archived`.
Task and memory lists no longer accept the ignored `archived` field.
Conversation archives, report archives and deleted memories keep their own
filters.

## Interrupted runs

Run details retain each tool outcome. Mira receives the previous interrupted run's recorded actions when work continues in the chat. She checks current task, job or destination state before deciding what remains. New actions use their usual permissions.

Conversation history, conversation lists, reports, automations, task columns/progress,
the file library and memory load additional
pages automatically when their scroll boundary becomes visible. Failed page requests
retain the loaded content and offer retry. Chat prepends history without moving the
reader, keeps live replies below it, and catches up missed live pages after reconnecting.
Only the live transcript page polls; loaded historical transcript pages are not repolled.
Chat action summaries use the shared request controls with paginated history,
including retained actions without a live conversation.

### Chat activity and provider allowance

**Activity** combines tool outcomes with public progress updates from
the lead and its assignments. Expand the latest activity to see earlier
steps, reported web searches, file reads, handoffs, task updates and
review outcomes. Event detail depends on what the provider and tool
actually reported. Open a recorded command to see its target, exit code
and retained output when available. Output is fetched on demand.

Use **Steps** to switch between a plan and its specialist flows when both
are present. In a running manual chat, select an unfinished step to
attach a note to that exact step.
Check the delivery label on the message. If the plan changes before you
send, select the new step or remove the reference. A review follow-up
quotes the selected findings separately from your own text.

Turning off **Show activity** hides the timeline and steps. A running turn
keeps a brief status. **Show files and changes** controls the file and Git
shortcuts independently. A failed refresh leaves the last timeline available
for inspection. Failure to load an older page does not invalidate a current
reading.

Manual chat records the command after the SSH transport sends it, then adds its
exit code and output when the host confirms the outcome. Code jobs add their observed
results to the originating tool receipt. Each output stream retains up to 4,096
characters. Credential queries and recognizable secret-bearing output are withheld
before storage. Older receipts keep the details originally recorded. Codex's
native shell is disabled in Mira. ChatGPT runs use the same Homelab tools.

**Files and changes** collects the chat's attachments, returned code-job files and
confirmed edits to explicitly assigned workspace files. Open a patch to inspect additions
and deletions with the same language highlighting as the editor. The full patch is available to download when its preview is incomplete. Large edits and unavailable patch files retain
their recorded path and any known counts. Terminal commands contribute files when their
job returns them to the conversation.

The chat header's **quota** belongs to the provider of the chosen model, ChatGPT's or
Claude's, and shows provider-reported remaining percentages, reset times when supplied,
and observation time. Each limit's windows read from the shortest. Claude's windows are
the session, the week and, when the account has one, Fable's own week, which Claude
Code reads from every response during runs whatever their status, each marked with when
it was reported. Missing
or stale telemetry is shown as unavailable and never interpreted as a full allowance. Quotas do not independently
prove model availability. When the chat header leaves the model, context and quota
too little room for their words, before the row would wrap, the model and the quota
show their icons alone and the context its number: the model's icon turns amber when
its settings are unavailable, and the quota's amber when it is unavailable or at 20 %
or less, red when it is spent.

Generated, imported and browser-downloaded files allow up to 100 attachments per run.
Files retain their originating reply even as more commentary arrives; files created before
the first reply attach to that first reply. Existing artifact links are backfilled using file
creation time and reply boundaries. Long attachment lists in Chat and Mail show a
count and scroll within the message. More rows appear as you scroll. The inspector
can step through the entire set of available files from the first preview.
Attach up to eight files per chat message, each up to 25 MiB.
Choose files, drag them into the composer or paste supported files.
Individual uploads show progress and can be cancelled or retried. A
retry of the same upload reuses its file ID. Provider image-context
limits apply separately.

New automation forms and five of the six [presets](../backend/src/mira/automations/presets.json)
default to 15 minutes. **Memory review** has a 10-minute budget. The editor
allows up to 60 minutes. Review the saved budget on existing schedules before enabling them.

## File library

**Files** in the navigation lists every file uploaded to Mira or made by her agents. The
composer's attachment dialog opens the same library to choose files for a message. The
rail searches file names and selects a source: **All files**, **Recent** (the last seven
days), **Uploads**, **Mira**, each specialist agent that made files, **Automations**,
**Tasks** and **Not in a chat**. Tabs narrow the source to images, documents, code,
spreadsheets, audio and video, or other files. Every source and tab shows its count; the
type counts follow the chosen source and the search. Narrow windows replace the rail
with a source menu.

The grid shows images, SVG drawings and PDFs as thumbnails and other files as a coloured
type badge. A JPEG photo fills its tile; other thumbnails, such as a transparent logo, a
GIF's first frame, a drawing or a PDF page, show whole inside it. The masonry layout keeps each picture's proportions, and the list adds type, size and date.
A file's menu opens or downloads it, shows it in its chat at the message that carries it,
attaches it in the composer's dialog, or deletes it after confirmation. The viewer steps
through the listed files with its arrows or the left and right arrow keys. It shows the
original image, animated for a GIF; an SVG drawing as an image, where it runs no script
and loads nothing; a stored PDF in the browser's own viewer when supported; and
text documents as extracted text. When the browser lacks a PDF viewer, the server
renders the selected page as an image, as it does for Mail. Use the page number
and Enter to jump to a page. Arrow keys on the page controls turn pages. The
file controls still switch files. **Text** shows a bounded PDF text preview.

Chat, Mail and Files can play recordings in the inspector. Press play to start.
The player uses the browser's controls, keeps arrow keys for seeking while focused
and stops when you close the inspector or change files. The server identifies
MP3, ADTS AAC, WAV, FLAC, Ogg, MP4 (including M4A), QuickTime, WebM and Matroska
from the file bytes. Playback depends on the device and codec. If the browser
cannot play a recording, the original is still available to download. Models
receive the name and media type without audio, video frames or transcription.

Chat, Files and Mail show the paragraphs, headings and tables from Word and
OpenDocument text files. Select a worksheet or slide to see saved values and text
in workbook or presentation order. Large tables use the inspector's scroll area.
These views omit embedded objects, drawings, notes and page layout. Dates and
formatted numbers in Excel can appear as their underlying numbers. A formula
shows only its saved result, which may be stale or absent. No macros, external
links or formulas run. Download the original for full fidelity. Encrypted files
and legacy binary DOC, XLS and PPT files have no reader.

The dashboard accepts up to three concurrent uploads, at most two per owner.
Each upload must finish or advance by at least 256 KiB within ten seconds,
with a two-minute limit for the whole transfer. A timeout returns HTTP 408.
Two separate slots remain available for stored document and mail previews.
Requests over their concurrency limit receive HTTP 429 before reading file
bytes. The document helper processes at most two complete files at a time
without queuing additional buffers.

The reader checks the package contents and reads only relevant XML parts in
memory. It limits each package to 4,096 parts, 32 MiB of inflated XML across
all reads and 500,000 XML nodes per part. The preview stops at 256 sections,
256 columns, 16,384 section titles, paragraphs and cells combined, or 256,000
UTF-16 code units. A shortened preview carries a warning. Agents receive plain
text with section names and tab-separated rows in chunks of up to 48,000 units.
Use `mira_attachment_read` with `nextOffset` until it is null, and check
`extractionTruncated` for the overall limit. Files are always untrusted input.

Files keep the sandboxing content security policy of every file response, and a
drawing opened on its own downloads. **Select** chooses several files to download, delete or attach together;
a message still carries at most eight. Up to 100 selected files are deleted in one
request and one transaction: when one is missing or still in use, none is deleted and the
reason names that file.

Thumbnails are made on the server the first time the library asks for one
(`?preview=thumbnail` on the file's route, with the same owner check). Stored PNG, JPEG,
GIF and WebP images, at most 12,000 pixels on a side and 192 MiB decoded, are turned
upright and reduced to 640 pixels on the longer side; animated images use their first
frame. SVG drawings up to 5 MiB are drawn with resvg at 640 pixels on the longer side,
at most 128 elements deep. Only pictures embedded as `data:` URLs, of at most 16 million
pixels, are drawn, never files, URLs or nested drawings, and text uses the system's
fonts. A PDF's first page is drawn on white at the same size with hayro, in Rust.
Thumbnails with transparent pixels are PNG, others JPEG at quality 80.

Each thumbnail is made by a child of the backend binary (`homelab-backend picture`) with
no environment. It is killed after 10 seconds and, on Linux, limited to 512 MiB of
address space and 15 seconds of processor time; at most two run at a time. When the
child fails, crashes or hits a limit, an empty marker records that the file has no
thumbnail, so it is never tried again. The thumbnail is kept beside the stored file and
removed with it; the browser may keep it privately, as it never changes. Retention
cleanup also removes, at most every ten minutes, temporary thumbnail files older than
ten minutes and thumbnails of files that are deleted or gone. Other files, and files the
child cannot draw, have no thumbnail and show their type badge; the original is never
sent instead.

A file's source is derived when the library is read; nothing new is stored. The earliest
message of a live conversation that carries the file decides. The operator's message
makes it an upload, and an assistant reply makes it the work of that reply's run: its
specialist, helper or Mira, and its automation or task. Only an identified Mira run
counts towards **Mira**. A removed profile leaves the label **Former specialist**. A missing
run or a caller without agent access gets no attribution beyond **Agent**. A code-job result or run file that no message
carries belongs to the job's or run's work. Files in no live conversation, such as an
upload that was never sent or a file of a deleted chat, are **Not in a chat**. Sources
overlap: Automations and Tasks contain agents' files, and Not in a chat keeps a file's
agent.
Images, PDFs, Office and OpenDocument files are grouped by verified type.
The extension sorts the rest into
documents, code, spreadsheets and audio and video. `mira_files_list` gives MCP clients
the same filters, pages and counts as the dashboard, and never returns storage paths.
What a file's source names is read under its own grant as well as `mira:files:read`: a
token without the conversations, agents, automations or tasks read grant gets no
conversation, agent or automation on a file, no count of the sources by them, and is
refused those sources as filters.

### Work files

**Chat attachments** shows files attached to messages in live chats. **Work files**
shows files with a job or run marker and no such message. Both require chat read
access. Unclassified files remain under **All files**. These filters never change
retention or establish whether deletion is safe.

[Workspace snapshots and skill plans](../backend/src/mira/product.rs) can create
`edits.json`, the structured edits used for a code check. The [check runner](../backend/workspace/src/bin/homelab-check/workflow.rs)
writes `check-result.json` for the outcome and `check-log.txt` for the command log.
Code checks return `changes.txt` with the normalized Git patch or a note
that no patch was supplied. Large text diffs use Git's binary patch format when needed
to keep a complete, applicable change within the attachment limit.

[Cleanup](../backend/src/attachments/expired.sql) only considers files marked with a
work run or code job. A file must be at least seven days old and no longer protected
by recent or pending work, reviews, mail or GitHub publications. The code host
records job ownership for outputs. Generating a file with a run-derived ID alone does not set
the work marker. Filenames cannot establish origin or expiry. Files sent as chat
attachments in either direction stay in **Files** until the operator deletes them.
After chat deletion, the library lists them under **Not in a chat** if no other
chat carries them. Existing files with uncertain sharing history also require
manual deletion.
