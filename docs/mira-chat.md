# Chat, channels and specialists

Use [Knowledge and Memory](knowledge.md) to choose what a conversation can recall.
See [Mira](mira.md#choosing-who-runs-work) for delegation, review and execution policy.

## Messages and attachments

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

## Quick chat and calls

Open the Mira button in the corner to resume your last open chat, switch conversations
or start a new one. **Open full chat** keeps the selected conversation and its draft.
A moving ring signals work and a question mark signals a pending request.

The phone button [calls Mira](mira-runtime.md#call-mira) with access to the chat and its
enabled tools. Anyone the microphone picks up can ask for private information or
answer a pending request. Speech appears alongside typed messages. **Chat settings →
Save calls as chat messages** keeps spoken messages after hang-up by default.
Work sent to Chat remains available either way.

Tap the preview in Chat or quick chat to enlarge or shrink the camera or shared
screen. You can switch cameras on a phone and navigate the dashboard while
sharing. Stop sharing from the call or the minimized control.

Questions and approvals appear above the message box in Chat and below the
controls in a compact call. Reply by voice or tap the card. **Review** shows
the exact change. For a command or private change it opens automatically.
Keep the details visible and wait for Mira to ask before saying yes or no in
Norwegian or English. If the answer is unclear, use the buttons. Signing in
again can still be required.

## Models and fallback

- A conversation's model, Thinking, speed, compaction, partner and fallback are
  chosen in the header's model settings, which a new chat also has before its first
  message. Chat settings hold its agent, Realtime model, context and display. **Settings →
  Agents and models** holds the shared default model, a thinking level for it
  and a default fallback model. When a conversation, task or automation leaves
  both model and Thinking open, it uses the assigned specialist's selection if
  present. Otherwise it inherits Mira's. Calendar reminders inherit Mira's
  defaults unless the operator chooses a model, Thinking level, partner or fallback
  under **Wake Mira**. Each choice applies to that wake only. Turning off
  the wake clears those choices. A wake already queued keeps its settings
  until the operator reschedules it. Ordinary notifications need no model.
- **Use Mira's model** follows the shared selection. **Use ChatGPT's default**
  and **Use Claude's default** follow the named account even if Mira changes
  provider. These choices appear only when the provider identifies a default.
  The picker shows the current model alongside each choice. Pick a specific model
  by name to keep it across provider changes. The fallback is always a named model.
- An unpinned Mira follows the current account's published default, even when
  its previous model is still available. A deployment pin takes priority.
  If a fixed shared model leaves the catalog, Mira uses another model on the
  same account until the choice returns. A named provider preference with no
  reported default waits or uses the configured fallback. Work resolves its
  model when claimed and uses only supported Thinking levels and speeds.
  A running attempt keeps the model it started with.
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
  Scheduled work, event deliveries and Mira calendar reminders check the
  selected model, applicable fallback and optional partner before queueing.
  If none can run, a one-time schedule waits for availability and a reminder
  still has its original
  deadline. The executor rechecks the account before work starts. Personal
  calendar reminders are delivered independently of model availability.
  Codex names the cause of a failed turn, and Claude Code reports a rejected allowance
  or a failed model request. By default a model can take over before the run
  writes a reply, calls a tool, attaches a file or accepts guidance. Work that
  needs attention keeps that outcome. Within the run's time limit each model
  can take the lead once. A fallback model keeps the work's thinking
  level and speed when it offers them and uses its own defaults otherwise. The run
  records the model it is on and the models that could not run it, with why: its
  details show both and its activity gets a work note for each move. A reply a fallback
  model wrote says so in a muted line beneath it, such as "Answered with Haiku ·
  GPT-6.2-Sol is rate-limited or out of allowance", and background work that completes
  on one says so in its run's message. With collaboration off the chat header
  keeps showing the chosen model. When all attempts fail the run has a message
  naming each model tried and why, which a chat shows under the turn. A run that
  returns to the queue tries its own model first again. An assignment it gives a
  helper, or an agent without a model of its own, runs on the model and thinking level
  the run is on, a fallback model included. Changing a fallback model needs Mira
  connected and accepts only a model she offers; one kept as it was saves while she is
  disconnected. A conversation keeps its own in its settings as `fallbackModels`; an
  automation keeps its own beside its settings. Mira's own tools cannot change a task's
  fallback model.

## Collaboration

Choose a lead under **Model** and a second named model under **Collaboration**.
The default is **Off**. The two models can belong to different providers.
Both receive the assignment and use their accounts' allowances. Choose a separate
**Fallback model** if you want a third model available. Changing a choice
affects the next run. The chat header shows the active pair or the surviving lead.

- The models suggest approaches independently. The lead compares them, divides
  work, shares new evidence with the partner and delivers one answer. Activity
  records the stages and model switches. Private exchanges stay out of chat.
- The partner can investigate in parallel. In a permitted Main checkout the
  lead can hand off specific files and wait for edits. Only the lead runs
  commands, asks you questions, publishes or acts on other systems. All
  existing approvals, specialist limits and required reviews still apply.
- Choose a partner on a task, schedule or **Wake Mira** in its model settings.
  A task with a linked chat uses that chat's settings. A work specialist keeps
  its configured model. If it uses the chosen partner, the parent lead can
  join as its partner. Each formal review still runs separately on the exact
  result. A partner's opinion cannot satisfy a required review.
- An unavailable model gives way to the unused fallback first. If only one
  distinct model is available, it continues alone. The partner can take the lead.
  A handover preserves recent findings, saved task progress and confirmed
  work in the isolated checkout. An uncertain write, external action, generated
  attachment or delivered operator update prevents an automatic replay.
  Verify the recorded result and current state before continuing.

## Specialist profiles

- **Settings → Agents and models** manages all profiles. **Manage agents** in
  Chat opens the same section. The dashboard's first request for agents, flows
  or schedules adds Coder, Reviewer, Researcher, Monitor, QA, Planner, Designer,
  Recovery, Writer and Correspondent once. It skips
  existing names regardless of case and stops at the 24-profile limit. The
  `system:agents` setup event in `mira_audit` must survive retention and restore.
  A deleted or renamed starter stays that way. Existing teams stay unchanged.
  To add Writer to an existing team, create a specialist in Settings using
  [the starter profile](../backend/src/mira/agents/starters.rs) and turn on
  **Code edits** for documentation work. Coder and Writer can edit the delegating
  run's open code workspace. Monitor, QA and Planner can create or update tasks
  and appointments and create reports. Reviewer, Designer, Researcher, Recovery
  and Correspondent only read when delegated a subtask.
  These are initial delegation settings. Setup never changes an existing
  profile or pins a model. When setup creates both
  Coder and Reviewer, it also tries to add **Code review** and assign
  that new flow to the new Coder. A new installation also gets
  [paused schedules and two shared flows](mira.md#starter-schedules).
  **Correspondent** leads the incoming email schedule under that schedule's
  permissions. The profile does not enable mailbox access or sending.
- Use **Writer** for documentation, runbooks, examples and other writing.
  For example, create a flow in **Settings → Agents and models** with Coder
  (Work), Writer (Work), Reviewer (Review) and QA (Review). Ask Writer to check
  the actual changes and update affected guides before the final review.
  Keep the provider preference and instructions of any required reviews.
  Writer uses the same delegated workspace permission as Coder. The writing
  brief guides its edits but does not restrict file paths. A review step
  remains read-only. Without edit access Writer can return proposed wording.
  To contribute to [Knowledge](knowledge.md), a delegated writer also needs
  **Changes** and access to shared knowledge. Otherwise the parent can save
  the verified finding. A public documentation PR needs its own approval.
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

## Channel participants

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

## Replies and operator decisions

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

## Handoffs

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

## Reactions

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

## Questions and channel membership

For a decision that blocks work, `mira_request_user_input` shows one to three
questions together. Each question accepts a written answer and up to six suggested
choices. An answer clarifies the request. Actions that need a separate confirmation
use their own controls.

A question can include a short summary of the findings you need to choose.
Only your selected or written answer counts as your instruction.

When a model takes over, Mira supplies recent tool outcomes separately from
your messages. The model can read older entries and page through longer results
with `mira_work_results`. A private chat can continue its own earlier manual
work. Tasks, channels and delegated chats only recover their own current run.
Each read checks the
current run and the original tool's permissions. Other chats use the separate
history controls. History lookups must go through those controls again.
A result never grants permission to act.

Mira keeps up to 8 MiB of recent text results in process memory for up to two
hours. The next model you select, including a configured fallback, can receive
these results. After expiry, eviction or restart, the saved activity entry
remains available. It can be an excerpt. The tool identifies the source and any
omissions. Hidden output and screen images are excluded. No result is copied
into the operator's answer.

Transient provider checks stay behind questions and approvals. A sign-in
in progress and a disconnected executor still take priority.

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

## Navigation and commands

- Chat remembers the last conversation viewed in the foreground on this device
  for each account. Only its ID is stored locally. The server checks ownership
  and skips archived or deleted conversations. With no usable ID, Chat opens
  the newest conversation in history or a blank chat if history is empty.
  Direct links and explicit new chats take precedence.
- Drag the divider beside Chat history to resize it. With the divider focused,
  use the arrow keys, Shift for larger steps, or Home and End for the limits.
  Double-click or press Enter to reset. The device remembers the history and
  workspace widths separately. On narrow screens or with a workspace open,
  open history from the chat header.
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

## Conversation list

- The chat sidebar has four sections. Channels lists each channel with its threads.
  Agents lists Mira first, as Team lead with her own picture, with the conversations
  in no channel and with no agent, a deleted agent's included; then each agent with
  its conversations outside a channel. **Archived** holds manually archived chats.
  **Task archive** holds chats automatically archived when a task finished. Both
  start closed, have separate counts and open during search. The most recent
  archive action decides where a conversation appears. Restoring a task chat and
  archiving it manually places it in **Archived**. Each conversation appears once.
  The browser remembers which sections, channels and agents are open.
  Mira starts open. Each row shows a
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

## Read status and conversation files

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
- For archived chats, `mira_conversations_list` accepts `archiveSource` set to
  `manual` or `tasks`. Omitting it returns both. The conversation count includes
  both groups and reports the automatic subset as `taskCount`.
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

## Live updates

A follow-up sent while Codex is answering can interrupt the text in progress.
Chat keeps that text separate from the final reply. A confirmed final answer
on the same turn can complete the run once the follow-ups are acknowledged.
An interrupted fragment on its own cannot establish success.

- An open chat follows its conversation over a WebSocket at
  `/api/mira/chat/changes`, under the same sign-in and origin checks as the
  dashboard's other browser connections. The server sends only the fact that the
  conversation changed, at most five times a second while a run is active, and the
  chat then reads it through `mira_conversations_read` as before. One watcher reads a conversation for every chat and tab that follows it. An operator may have 16 conversations watched, with 32 connections on each. Each connection checks the session again every 15 seconds without extending it, so signing out or revoking the session ends the notices. The connection is
  closed after ten minutes and opened again, which checks the session again
  without counting as activity, so an untouched chat still signs out when it is idle.
  Without the connection the chat reads on its timer, every 750 ms during a run.

## Chat activity and provider allowance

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

New automation forms default to 15 minutes. The [presets](../backend/src/mira/automations/presets.json)
allow 5 minutes for incoming email and task changes, 10 for memory review and
the two investigations, and 15 for other jobs. All steps and the lead share
that limit, including time spent waiting for a specialist. The editor allows
up to 60 minutes. Review the saved budget before enabling a schedule.
