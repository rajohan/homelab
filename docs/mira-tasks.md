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

## Shared calendar

Open **Calendar** to select a day, add an appointment, or edit an existing event.
Timed appointments appear in the viewer's local time zone. All-day appointments
keep their dates across time zones. For a multi-day event, **Last day** is inclusive
in the editor. The API stores the following midnight as its exclusive end.

Mira can list the signed-in operator's appointments, add an event, reschedule it or
remove it from chat. Calendar writes follow the task board's existing action
permissions and proposal review. An edit to an older revision requires reopening
the appointment. Appointments and work items have separate lifecycles.

An appointment can have two independent reminders, both off by default. The
operator reminder appears in the personal notification inbox and opens the current
appointment. Missed notifications arrive when the dashboard worker returns.
The Mira reminder opens a conversation for Mira to summarize the appointment and
its preparation. It uses the automatic queue, reads only the scheduled event and
can wait for an available model, queue space or **Automatic work** to resume.
Mira skips a wake that has outlived the appointment. An explicit reminder at the
end of a timed appointment gets one scheduler minute to start. For all-day
appointments with a saved IANA time zone, Mira can start until the exclusive end
at local midnight in that zone, including daylight-saving changes. Older floating
dates without a zone retain their last possible midnight across time zones.

The editor records the source time zone alongside the UTC instants. Mira's
calendar tools return local clock times with their UTC offsets and zone name.
An event edit that omits the zone keeps its existing zone. For older unzoned
events, Mira uses the requested display zone or its scheduling zone, Europe/Oslo,
and labels it as a fallback.

Changing a reminder replaces its pending delivery. Removing it or deleting the
appointment cancels a pending wake and requests cancellation of any running wake.
Editing the title or notes retains an already delivered reminder.

## Starting and continuing work

Assign an unfinished task to Mira, open its details and select **Start work**.
Optional instructions narrow the next run. Mira receives the saved description,
completion criteria and task reference, and records verified progress through the
same product tools used in Chat. An existing task conversation is reused; an
archived conversation must be restored before work can continue.

The **Work** section shows only this task's runs, with the shared responsive table,
stop action, conversation links and bounded history continuation. **Continue work**
opens another turn in the same conversation. Mobile actions occupy the available
width and task details scroll inside the viewport-bounded shared dialog.

A stable request ID prevents a lost response or double submission from creating
another run. Manual and due-task starts share one task admission lock; a task can
have only one queued or running execution. Completed, blocked or operator-assigned tasks
cannot start through this action. Stop or finish an active run before deleting
its task. Deleting a conversation detaches the task link so a later explicit start
can create a new conversation.

Automatic starts reuse the same task admission, conversation and saved model as Run. Ordinary code work uses Main, including in older task conversations.
They use general worker capacity and leave the foreground worker and reserved
queue slots available to direct user requests. Global automatic-work pause defers
starts; stale requests expire after one day. Blocked, completed, operator-assigned,
deleted or archived work cannot start.

Only the operator can change automatic start; Mira's task tools and proposals
cannot enable it. Switching to Run cancels the eligibility of queued automatic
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

Linking a task to an existing conversation atomically adopts its previously unassigned runs. Queued/running work and unresolved outcomes therefore participate in the same admission and recovery checks as explicit task starts. Linking shares the task admission lock and rejects any adoption that would create two active task runs. The editor rejects conversations associated with another live or historical task; old ambiguous records remain blocked until separated.

Upgrade migrations adopt existing unambiguous task/conversation runs, including active and uncertain history. Conflicting live or historical task associations stop the migration with an actionable message; they are never assigned arbitrarily.

Generated task turns persist only the task reference and the operator's optional instructions. The executor reads current task details through its scoped tool instead of copying title, description or completion criteria into the conversation. New task conversations use an abbreviated task reference. Legacy migration also adopts runs linked to deleted tasks, so deleting a task cannot leave its old uncertain conversation unrestricted. Ambiguous retained links fail migration closed.

## Change assessments

An enabled **Task created or changed** event automation wakes Mira after human-created tasks, saved edits (including board moves) and progress notes. Five seconds without a newer edit coalesces rapid changes into one assessment of the latest saved task. Changes older than a day and changes made during an intentional pause are not replayed. Deleted tasks, superseded queued assessments and assessments that expire while waiting for a worker are skipped. Partial audit indexes support recent-change discovery and the latest human edit per task without scanning unrelated historical activity.

These runs can read tasks, progress, run outcomes, reports and pause reasons, and save a private report. Their server-provided tool catalog excludes task changes, drafts, external integrations, computer control and code execution. They do not start the task itself: use **Start work**, **Continue work**, or the task's separate automatic-start setting for execution. Reports and Mira's own actions do not trigger another assessment. A reviewed human approval of a task proposal is a human edit and may produce an assessment, but the assessment cannot create another proposal.

Each assessment automation has its own pause and notification policy. Results use the existing Reports and notification components. Ordinary task execution and automatic assessments share task admission, so they cannot run on the same task simultaneously.

## Steering ongoing work

Human edits and progress notes on an active task are coalesced and delivered through
Codex `turn/steer`, fenced to the exact provider turn and executor lease. Mira reads
the current saved requirements and progress, and adjusts the ongoing work. Successful
acknowledgements advance a durable edit cursor; a lost or mismatched acknowledgement
requires review rather than replay. An edit that arrives while the turn is ending
continues the same conversation once after the previous run completes.

An operator progress note on a started, in-progress task also continues its linked
conversation after a run finishes. Several pending notes can be read together.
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
board edits and pending messages in the task's chat. If Mira closes the task first,
the chat tells the operator to reopen it before sending another message.

Moving an active task to **Blocked** or **Done**, or assigning it to the operator,
prevents new tool calls immediately and requests interruption at the next lease check
(within five seconds). An interrupted action retains its recorded outcome.
Moving **Blocked → In progress** requests continued
work only if this owned task already has a user-started run in its linked conversation.
In Run mode it never starts a new, previously unstarted task; automatic-start tasks can start when the operator makes them ready. A rapid unblock waits for the old
run to stop. Archived/deleted conversations, reassignment, completion and a newer explicit
Run or Stop prevent stale continuation. A new operator progress note on an in-progress task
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

## Rollout

The additive migration defaults all existing tasks to Run. Deploy dashboard and Mira together. Before rolling back to a worker that predates automatic-start revocation, cancel queued automatic task runs; older workers do not enforce the new mode-change fence.
