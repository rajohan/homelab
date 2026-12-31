# Mira task execution

A task moves from **To do** to **In progress** when a worker starts its first
manual or automatic task run. A queued run, reminder or assessment leaves its
status unchanged. Task links in the conversation use the board number, such as #5.
New tasks default to **Run manually**. Choose **Start automatically** in a task's
editor to start it when you enable that option on a ready task, assign a ready
task to Mira, or move it from Blocked/Done to To do/In progress. Saving ordinary
text edits does not restart finished work. Run remains available in either mode.
Moving an already started task from
**Blocked** to **In progress** continues its existing conversation. A finished run
does not automatically mark the task complete.

Reports and run history keep their original outcome when a linked task is
deleted. Only a current task owned by the same user supplies a task ID.
When `taskUnavailable` is true, use the report or run without looking up
the task or its progress. A completed task on the board keeps its link.

## Shared calendar

**Calendar** keeps the selected date when switching between **Month** and
**Week**. Select a day to see its agenda, then open an event to edit it.
When a title fits, the number underneath counts the other appointments.
Compact dates show a dot for one event and the total for several. On
small screens, **Expand week schedule** restores all seven previews.
Each strip represents one local day. The marker on today's strip follows
the current minute, including on days with a clock change.

A new timed event suggests an end one hour after its start until you
choose an end. Changing the start of an existing appointment keeps the
saved end. Correct an invalid interval before saving.
Timed appointments appear in the viewer's local time zone. All-day appointments
keep their dates across time zones. For a multi-day event, **Last day** is inclusive
in the editor. The API stores the following midnight as its exclusive end.

Mira can list the signed-in operator's appointments, add an event, reschedule it or
remove it from chat. Calendar writes follow the task board's existing action
permissions and [receipt rules](mira-permissions.md). An edit to an older revision requires reopening
the appointment. Appointments and work items have separate lifecycles.
For disruptive work see [maintenance windows](monitoring-operations.md#maintenance-windows).
Check for a planned interruption before creating another one. Homelab jobs
record their own expected downtime at dispatch.

An appointment can have two independent reminders, both off by default. The
operator reminder appears in the personal notification inbox and opens the current
appointment. Missed notifications arrive when the dashboard worker returns.
The Mira reminder opens a conversation for Mira to summarize the appointment and
its preparation. It uses the automatic queue, reads only the scheduled event and
can wait for an available model, queue space or **Automatic work** to resume.
Mira skips a wake that has outlived the appointment. An explicit reminder at the
end of a timed appointment gets one scheduler minute to start. For all-day
appointments with a saved IANA time zone, Mira can start until the exclusive end
at local midnight in that zone, including daylight-saving changes.

The editor records the source time zone alongside the UTC instants. Mira's
calendar tools return local clock times with their UTC offsets and zone name.
An event edit that omits the zone keeps the existing zone. Check the time
zone shown by the calendar before confirming a reminder.

Changing a reminder replaces its pending delivery. Removing it or deleting the
appointment cancels a pending wake and requests cancellation of any running wake.
Editing the title or notes retains an already delivered reminder.

## Starting and continuing work

Assign an unfinished task to Mira, open its details and select **Start work**.
Optional instructions narrow the next run. Mira receives the saved description,
completion criteria and task reference, and records verified progress through the
same product tools used in Chat. An existing task conversation is reused.
Chats archived automatically on completion stay available through the task and
in Chat under **Task archive**. Reopening the task restores a chat archived by
that task. A chat archived manually stays in **Archived** until you restore it.

**Work** lists runs for this task with actions to inspect, stop or open
the linked conversation. Scroll for older results. **Continue work** opens
another turn in the same conversation. **Link PR** connects the task to
an existing pull request. Open **Git** to inspect the associated changes.

A stable request ID prevents a lost response or double submission from creating
another run. Manual and due-task starts share one task admission lock; a task can
have only one queued or running execution. Completed, blocked or operator-assigned tasks
cannot start through this action. Stop or finish an active run before deleting
its task. Deleting a conversation detaches the task link so a later explicit start
can create a new conversation.

Automatic starts reuse the same task admission, conversation and model choices
as Run. Set [Collaboration](mira-chat.md#collaboration) in **Agent and model**
before linking a chat, or in the linked chat's model settings. Ordinary code
work uses Main.
They use general worker capacity and leave the foreground worker and reserved
queue slots available to direct user requests. Global automatic-work pause defers
starts; stale requests expire after one day. Blocked, completed, operator-assigned,
deleted or archived work cannot start.

Only the operator can change automatic start. Mira's task tools cannot enable it. Switching to Run cancels the eligibility of queued automatic
starts, including if automatic start is enabled again before they are claimed.
It does not interrupt an already running turn: use Stop for that. Stop never
retries the same request. Individual task pauses use Blocked; resuming already
started work retains the existing behavior in either mode.

This setting starts task work, not new external access: conversation permission
mode, integration pauses, approval requirements and PC/browser grants still apply.
Changing startup mode while work is already running does not request another turn.

## Uncertain results

Chat, **Continue work**, and a new progress note on an active task can continue from an interrupted run. Mira checks the recorded outcomes and current state before retrying an action. Historical tool receipts retain their original status.

## Qualification

Ordinary messages in a task-linked conversation use the same task admission lock as explicit task starts. They appear in task execution history and cannot overlap automatic work in another conversation. A conversation shared by multiple tasks must be split into separate task conversations before further work; the server does not guess which task owns a continuation. Identical request retries still return the original run.

The task identity also follows historical task-tagged runs, including separate conversations created by due-task automations. Relinking the task does not turn those chats into unrestricted ordinary conversations. Deleted task context cannot start new work, and ambiguous historical associations require a separate conversation.

Linking a task to an existing conversation atomically adopts its previously unassigned runs. Queued/running work and unresolved outcomes therefore participate in the same admission and recovery checks as explicit task starts. Linking shares the task admission lock and rejects any adoption that would create two active task runs. The server rejects new links to one-turn assignments and conversations associated with another live or historical task; old ambiguous records remain blocked until separated.

Generated task turns store the board number and the operator's optional instructions.
The executor reads the current task through its scoped tool. For a dependency update,
the conversation also gets instructions for reconciling the approved versions.

## Change assessments

An enabled **Task created or changed** event automation wakes Mira after human-created tasks, saved edits (including board moves) and progress notes. Five seconds without a newer edit coalesces rapid changes into one assessment of the latest saved task. Changes older than a day and changes made during an intentional pause are not replayed. Deleted tasks, superseded queued assessments and assessments that expire while waiting for a worker are skipped. Partial audit indexes support recent-change discovery and the latest human edit per task without scanning unrelated historical activity.

These runs can read tasks, progress, run outcomes, reports and pause reasons, and save a private report. Their server-provided tool catalog excludes task changes, drafts, external integrations, computer control and code execution. They do not start the task itself: use **Start work**, **Continue work**, or the task's separate automatic-start setting for execution. Reports and Mira's own actions do not trigger another assessment. Direct operator edits can trigger an assessment. An assessment cannot edit the task.

Each assessment automation has its own pause and notification policy. Results use the existing Reports and notification components. Ordinary task execution and automatic assessments share task admission, so they cannot run on the same task simultaneously.

## Correcting progress comments

In **Progress**, use **Edit comment** or **Delete comment** on your own
editable notes. Edits keep the author and position and show **Edited**.
Deletion requires confirmation. A version check prevents one tab from
overwriting or deleting a newer edit. A stale editor keeps the draft so
you can compare it with the current note.

Mira and a specialist can correct their own notes. A later manual turn
needs the same open conversation and specialist identity. A delegated
assignment cannot edit a parent's note or another assignment's note.
Outcome records that put work in **Blocked** or **Done**, job receipts
and scheduler updates stay read-only.

The active task receives corrections through the same delivery mechanism
as other task edits. Agent corrections are context for the work. They
grant no authority and cannot trigger a new operator turn. Deleting a
comment does not start idle work. It cannot recall a message already
delivered to a provider or undo a completed action.

## Steering ongoing work

Codex and Claude receive coalesced edits and progress notes from the same queue.
Codex uses `turn/steer`. Both must confirm delivery before the worker advances
the edit cursor. Mira reads
the current saved requirements and progress and adjusts the ongoing work.
A missing or mismatched acknowledgement requires review. An edit that arrives while the turn is ending
continues the same conversation once after the previous run completes.

An operator progress note on a started, in-progress task also continues its linked
conversation after a run finishes. Several pending notes can be read together.
Deleting one pending comment leaves other new or corrected comments eligible.
Only their current text is read.
An explicit stop stands until the operator resumes work or adds a new progress note.

If Mira loses the final confirmation of an operator request, the scheduler can
continue it once in the same chat. It reuses the original message, attachments
and settings, and checks the current task, newer instructions and recorded actions.
Mira inspects failed attempts, pending decisions and uncertain actions, continues
the remaining authorized work, and moves a task to Blocked if it needs external
input. The task receives results from its code checks once, including checks that
finish before the reply and drafts approved later. If confirmation is lost again,
the scheduler blocks the active task, records why and revokes its outstanding work.

Before Mira moves a task to **Blocked** or **Done**, the worker checks for unread
board edits, pending messages, outstanding assignments and other agents still
due to answer. Collect results with `mira_wait` before closing the task. Done also
requires pending job tracking and restart decisions to settle. The operator can
close work completed elsewhere. If Mira closes the task first,
the chat tells the operator to reopen it before sending another message.

Moving an active task to **Blocked** or **Done**, or assigning it to the operator,
prevents new tool calls immediately and requests interruption at the next lease check
(normally every eight seconds). An interrupted action retains its recorded outcome.
Moving **Blocked → In progress** requests continued
work only if this owned task already has a user-started run in its linked conversation.
In Run mode it never starts a new, previously unstarted task; automatic-start tasks can start when the operator makes them ready. A rapid unblock waits for the old
run to stop. A pending resume must be newer than the last task stop. Moving
a closed task back to In progress or assigning it back to Mira cannot revive
an older resume. An archived or deleted conversation and a newer explicit
Run or Stop also prevent stale continuation. A new operator progress note on an in-progress task
can start a fresh assessment after interruption or failure. Earlier actions retain their recorded outcomes.
Global automatic-work
pause applies both when queuing and claiming continuations. An already queued
continuation stays pending until the pause is lifted. Requests not yet queued expire
after one day instead of replaying old board actions after a long outage.

Operator-started tasks and their continuations have the same run time policy as manual chat.
Scheduled automations retain their configured time budgets. Continuations use the general
worker lane and automatic queue limits so direct user requests keep their reserved
worker and capacity. They preserve task admission and do not inherit expired
browser, computer, publication or spending permissions.
Updates consumed by active work do not create a second assessment report. Changes to
other tasks still use the individually controlled **Task created or changed** automation.

Continuation discovery advances a durable round-robin cursor after every bounded
batch, including batches deferred by a pause, full queue or busy
task. Blocked owners cannot monopolize later ticks. Deferred requests remain pending
and are revisited after other candidates, including after a scheduler restart.

Audit timestamps record the actual serialized write time. Completion takes the same
conversation/task locks before recording its terminal clock boundary, so edits from
older transactions cannot disappear between claim and completion.

## Task references and retries

Deploy dashboard and Mira together. Keep the existing task data and settings.
Task references use `{ "numbers": [1, 2] }`. Create a task without an ID or
version. Updates require both. A retry with an existing request ID and a different fingerprint
returns a conflict. Read the task history before starting a new run.
