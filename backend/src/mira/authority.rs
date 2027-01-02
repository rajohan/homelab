use super::{
    automations::MailScope, executor::collaboration::Peer,
    integration_records::mail::inbox,
};
use crate::{Error, access::Machine};
use sqlx::{PgPool, Row};
use uuid::Uuid;

// Proposals can outlive a run. Resolve the same delegation chain when a
// person accepts one and when the live executor asks to create it.
macro_rules! authority_limits {
 () => { concat!(delegation_chain!(),",
            ceiling AS (
                SELECT c.owner,c.parent_run_id,c.settings,0 AS level,
                    c.deleted_at IS NULL AND c.archived_at IS NULL AS standing FROM mira_runs r
                JOIN mira_conversations c ON c.id=r.ceiling_conversation_id AND c.owner=r.owner WHERE r.id=$1
                UNION ALL
                SELECT pc.owner,pc.parent_run_id,pc.settings,ceiling.level+1,
                    pc.deleted_at IS NULL AND pc.archived_at IS NULL FROM ceiling
                JOIN mira_runs p ON p.id=ceiling.parent_run_id AND p.owner=ceiling.owner
                JOIN mira_conversations pc ON pc.id=p.conversation_id AND pc.owner=p.owner
                WHERE ceiling.level<3),
            limits AS (SELECT owner,parent_run_id,settings FROM chain
                UNION ALL SELECT owner,parent_run_id,settings FROM ceiling)
") };
}
macro_rules! standing_limits {
 () => { "EXISTS(SELECT 1 FROM chain WHERE chain.parent_run_id IS NULL) AND NOT EXISTS(SELECT 1 FROM chain WHERE NOT chain.standing)
            AND (r.ceiling_conversation_id IS NULL OR (EXISTS(SELECT 1 FROM ceiling WHERE ceiling.parent_run_id IS NOT NULL)
                AND NOT EXISTS(SELECT 1 FROM ceiling WHERE NOT ceiling.standing)))" };
}
macro_rules! changes_allowed {
 () => { "NOT EXISTS(SELECT 1 FROM limits WHERE limits.parent_run_id IS NOT NULL
                AND NOT EXISTS(SELECT 1 FROM mira_agents g WHERE g.owner=limits.owner AND g.id::text=limits.settings->>'agent' AND g.may_change))" };
}
pub(super) mod inspection;
pub(in crate::mira) async fn still_authorized(
    db: &mut sqlx::PgConnection,
    id: Uuid,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(concat!(
        authority_limits!(),
        "SELECT EXISTS(SELECT FROM mira_runs r WHERE r.id=$1 AND ",
        standing_limits!(),
        " AND ",
        changes_allowed!(),
        ")"
    ))
    .bind(id)
    .fetch_one(db)
    .await?)
}

/// A specialist must run under the originating automation, including on Run now.
#[derive(Clone)]
pub(super) struct ScheduledFlow {
    pub id: Uuid,
    pub kind: String,
    pub budget: i32,
    pub manual: bool,
}

/// Constructed by the local executor from its own live lease, never from HTTP headers or a model.
#[derive(Clone)]
pub(crate) struct RunPrincipal {
    owner: String,
    id: Uuid,
    chat: Uuid,
    lease: Uuid,
    manual: bool,
    /// Granted for this mailbox only. Incoming mail runs are also bound to their event.
    mail_management: Option<i32>,
    mail_event: Option<String>,
    mail_scope: MailScope,
    direct_chat: bool,
    pub(in crate::mira) from_call: bool,
    browser: bool,
    report: bool,
    /// The brief and its specialist turns run without native web search or message content.
    brief: bool,
    scheduled_flow: Option<ScheduledFlow>,
    optional_report: bool,
    improvement: bool,
    assessment: bool,
    contextual: bool,
    pub(in crate::mira) repository_skills_only: bool,
    reminder: bool,
    recall: bool,
    history: bool,
    memory: bool,
    knowledge: bool,
    memory_upkeep: bool,
    /// Only a new model session can enter the shared half of daily upkeep.
    daily_knowledge: bool,
    reviewing_knowledge: bool,
    /// Limits of this private exchange survive every permission refresh.
    partner: Option<std::sync::Arc<Peer>>,
    /// The run works on an assignment another run delegated, or continues from such an
    /// assignment's answer. It may read, give and wait for assignments of its own, and
    /// change only what `working` and `coding` allow.
    delegated: bool,
    /// The run continues from an assignment's answer, which is not the operator's. It
    /// works within that assignment's permissions, opens no code workspace, and neither
    /// gives work of its own nor passes the conversation on.
    bounded: bool,
    /// The delegated run's agent, and every agent whose assignment led to it, is one the
    /// operator lets change things.
    working: bool,
    /// The delegated run's agent, and every agent whose assignment led to it, is one the
    /// operator lets edit in the code workspace. A run an assignment's answer started never
    /// is: it would open a checkout the operator's turn did not.
    coding: bool,
    /// The run answers the operator in a channel's thread, not a task the scheduler
    /// started or resumed. Only such a turn passes the conversation on: several agents
    /// answer only in a thread, and the next turn runs as the operator's, so pausing
    /// autonomy or automatic starts would not hold it back.
    passes: bool,
    /// The run is a turn in the operator's own conversation, Mira's or an agent's, so the
    /// operator and the agents read along: not an automation's, a reminder's, a task's or a
    /// delegated assignment's. Such a turn may react to the conversation's messages, also
    /// when an assignment's answer started it, since a reaction is shown like its reply.
    reacts: bool,
    dashboard: Option<Machine>,
    endpoint: Option<homelab_mcp_client::Endpoint>,
}
impl RunPrincipal {
    pub(crate) fn chat(&self) -> Uuid {
        self.chat
    }
    pub(super) fn reads_other_titles(&self) -> bool {
        self.has_grant("mira:conversations:read") && self.allows("mira_history_search")
    }
    pub(crate) fn lease(&self) -> Uuid {
        self.lease
    }
    pub(crate) fn id(&self) -> Uuid {
        self.id
    }
    pub(crate) fn owner(&self) -> &str {
        &self.owner
    }
    pub(in crate::mira) fn mail_management(&self) -> Option<i32> {
        self.mail_management
    }
    pub(in crate::mira) fn mail_scope(&self) -> MailScope {
        self.mail_scope
    }
    pub(in crate::mira) fn mail_reference(&self) -> Option<&str> {
        self.mail_event.as_deref()
    }
    pub(in crate::mira) fn may_label_mail(&self, inbox: &str, id: &str) -> bool {
        (!self.delegated || self.working)
            && (self.manual
                || self
                    .mail_event
                    .as_ref()
                    .is_some_and(|event| event == &crate::mail::reference(inbox, id)))
    }
    pub(in crate::mira) fn manual_activity(&self) -> bool {
        self.manual
    }
    pub(super) fn direct_chat(&self) -> bool {
        self.direct_chat
    }
    /// Only the root run can dispatch a flow pinned by the operator.
    pub(super) fn scheduled_flow(&self) -> Option<&ScheduledFlow> {
        self.scheduled_flow.as_ref()
    }
    /// Whether the run works within an assignment's permissions: on the assignment itself,
    /// or continuing from its answer.
    pub(in crate::mira) fn delegated(&self) -> bool {
        self.delegated
    }
    /// Whether the run may work in a code workspace: the operator's own run, or a
    /// delegated one whose agents may all edit code.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(in crate::mira) fn may_edit_code(&self) -> bool {
        !self.delegated || self.coding
    }
    pub(in crate::mira) fn web_search(&self) -> bool {
        self.manual || (self.report && !self.brief)
    }
    pub(crate) fn reminder_run(&self) -> Option<Uuid> {
        self.reminder.then_some(self.id)
    }
    pub(in crate::mira) fn reviewing_knowledge(&self) -> bool {
        self.reviewing_knowledge
    }
    /// The executor starts a separate session for these tools. Neither the
    /// provider nor an instruction in a page can select or change this scope.
    pub(in crate::mira) fn knowledge_review(&self) -> Option<Self> {
        if !self.daily_knowledge || self.reviewing_knowledge || self.partner.is_some() {
            return None;
        }
        let mut review = self.clone();
        review.reviewing_knowledge = true;
        review.knowledge = true;
        review.memory = false;
        review.recall = false;
        review.history = false;
        Some(review)
    }
    pub(in crate::mira) fn partner(&self) -> Option<&Peer> {
        self.partner.as_deref()
    }
    fn for_session(
        mut self,
        shared: bool,
        partner: Option<std::sync::Arc<Peer>>,
    ) -> Result<Self, Error> {
        self.partner = partner;
        if shared {
            self.knowledge_review()
                .ok_or_else(|| Error::forbidden("Shared Knowledge review is disabled."))
        } else {
            Ok(self)
        }
    }
    pub(crate) fn allows(&self, operation: &str) -> bool {
        if self.partner().is_some_and(|peer| !peer.allows(operation)) {
            return false;
        }
        if operation == "mira_collaborate" {
            return !self.reviewing_knowledge
                && super::executor::collaboration::available(self.id);
        }
        if self.reviewing_knowledge {
            return matches!(
                operation,
                "mira_knowledge_read"
                    | "mira_knowledge_search"
                    | "mira_knowledge_list"
                    | super::knowledge::CONTRIBUTE
                    | "tasks.list"
                    | "tasks.read"
                    | "tasks.progress"
                    | "tasks.references"
                    | "mira_reports_list"
                    | "mira_reports_read"
                    | "mira_reports_create"
            );
        }
        if self.reminder {
            return operation == "calendar.get";
        }
        if self.delegated
            && !passes_delegation(operation, self.working, self.coding, self.reacts)
        {
            return false;
        }
        if self.repository_skills_only {
            return match operation {
                "mira_improvement_status" | "mira_improvement_submit" => self.improvement,
                "mira_reports_create" => self.optional_report,
                "mira_controls_list"
                | "mira_dashboard_state"
                | "mira_skills_list"
                | "mira_skills_read"
                | "mira_attachment_read"
                | "tasks.list"
                | "tasks.read"
                | "tasks.progress"
                | "mira_runs_list"
                | "mira_reports_list"
                | "mira_code_executions"
                | "mira_code_result"
                | "mira_github_publications" => true,
                op if super::github::handles(op) => super::github::for_owner(&self.owner),
                _ => false,
            };
        }
        if let Some(grant) = super::operator::read_grant(operation) {
            return self.direct_chat
                && self.partner().is_none()
                && self
                    .dashboard
                    .as_ref()
                    .is_some_and(|m| m.is_mira_profile() && m.has_grant(grant));
        }
        if super::operator::handles(operation) {
            return self.direct_chat
                && self.partner().is_none()
                && self
                    .dashboard
                    .as_ref()
                    .is_some_and(super::operator::available);
        }
        if let Some(delete) = super::record_delete::action(operation) {
            return self.direct_chat
                && self.partner().is_none()
                && self
                    .dashboard
                    .as_ref()
                    .is_some_and(|m| m.is_mira_profile() && m.has_grant(delete.grant()))
                && (!matches!(delete, super::record_delete::Action::Conversation)
                    || self.history);
        }
        if super::dashboard::operation(operation) {
            return (self.manual || self.report)
                && self.dashboard.as_ref().is_some_and(|m| {
                    super::dashboard::allows(m, operation, self.manual)
                });
        }
        match operation {
            super::operations::backup::BACKUP => {
                self.manual
                    && self
                        .dashboard
                        .as_ref()
                        .is_some_and(super::operations::backup::permitted)
            }
            super::operations::PROPOSE => {
                self.manual && self.dashboard.as_ref().is_some_and(can_propose_restart)
            }
            super::operations::GH => {
                self.direct_chat
                    && super::operations::for_owner(&self.owner)
                    && super::github::for_owner(&self.owner)
            }
            super::operations::SSH | super::operations::TERMINAL => {
                self.direct_chat && super::operations::for_owner(&self.owner)
            }
            super::operations::DIAGNOSE => {
                self.manual && super::operations::for_owner(&self.owner)
            }
            super::operations::PUBLISH => {
                self.manual
                    && super::operations::for_owner(&self.owner)
                    && self.dashboard.as_ref().is_some_and(|m| {
                        m.has_grant("updates:publish") && m.has_grant("updates:read")
                    })
            }
            op if super::operations::handles(op) => {
                (self.manual || self.report) && super::operations::for_owner(&self.owner)
            }
            "mira_reports_create" => {
                self.manual
                    || self.report
                    || self.optional_report
                    || self.assessment
                    || self.memory_upkeep
            }
            "mira_controls_list" => self.manual || self.report || self.assessment,
            super::runtime::workspace::NETWORK => {
                self.direct_chat && super::runtime::workspace::offered(self.id)
            }
            op if op == "mira_code_workspace_open"
                || op == "mira_code_workspace_snapshot"
                || crate::mira::runtime::workspace::is_tool(op) =>
            {
                self.manual && crate::mira::runtime::workspace::offered(self.id)
            }
            inbox::COUNTS => {
                self.mail_scope == MailScope::Counts
                    && self.contextual
                    && !self.delegated
                    && inbox::for_owner(&self.owner)
            }
            // The brief has no other mail tools, including delivery history.
            op if self.brief && op.starts_with("mira_mail_") => false,
            op if op.starts_with("mira_mail_") && self.mail_scope != MailScope::Inbox => {
                self.mail_scope.event_only()
                    && self.mail_event.is_some()
                    && self.contextual
                    && match op {
                        inbox::organize::MANAGE => {
                            self.mail_management.is_some()
                                && inbox::organize::for_owner(&self.owner)
                        }
                        _ => inbox::handles(op) && inbox::for_owner(&self.owner),
                    }
            }
            inbox::organize::MANAGE => {
                (self.manual || self.mail_event.is_some())
                    && self.mail_management.is_some()
                    && inbox::organize::for_owner(&self.owner)
            }
            inbox::organize::PROPOSE => {
                self.manual
                    && self.mail_management.is_none()
                    && inbox::organize::for_owner(&self.owner)
            }
            op if super::integration_records::mail::chat::handles(op) => {
                self.manual && inbox::for_owner(&self.owner)
            }
            super::knowledge::CONTRIBUTE => {
                self.knowledge && (self.manual || self.memory_upkeep)
            }
            "mira_memory_create" | "mira_memory_update" | "mira_memory_delete" => {
                self.memory && (self.manual || self.memory_upkeep)
            }
            "mira_improvement_status" | "mira_improvement_submit" => false,
            op if super::integration_records::conversation::handles(op) => {
                self.contextual
            }
            op if inbox::handles(op) => self.contextual && inbox::for_owner(&self.owner),
            op if super::github::handles(op) => {
                self.contextual && super::github::for_owner(&self.owner)
            }
            "mira_attachment_read" => self.contextual,
            "mira_request_user_input" | "mira_dependency_package" => self.manual,
            "mira_flows_available" => self.manual && !self.delegated,
            "mira_agents_delegate" => self.manual && !self.bounded,
            "mira_wait" => self.manual,
            "mira_agents_pass" => self.passes,
            op if super::product::change(op) => self.manual,
            super::reactions::TOOL => self.reacts,
            "mira_images_generate" => self.manual && super::codex::images::available(),
            "browser_request" | "browser_stop" => self.browser,
            op if crate::browser::model::handles(op)
                || crate::companion::model::handles(op) =>
            {
                self.browser
            }
            "mira_work_results" => self.manual && self.recall && self.partner().is_none(),
            "mira_conversation_history" | "mira_history_read" => self.recall,
            "mira_history_search" => self.history,
            "mira_history_titles" => self.allows(super::record_delete::CONVERSATION),
            "mira_dashboard_state" => self.manual || self.report,
            "tasks.list" | "tasks.read" | "tasks.progress" | "tasks.references"
            | "mira_reports_list" | "mira_runs_list" => true,
            "calendar.list" | "calendar.get" | "mira_reports_read"
            | "mira_skills_read" | "mira_skills_list" => self.contextual,
            "mira_knowledge_list" | "mira_knowledge_search" | "mira_knowledge_read" => {
                self.knowledge
            }
            "mira_memory_list" | "mira_memory_search" => self.memory,
            // Publishing the produced report is a service action, not a grant to edit arbitrary reports.
            _ => false,
        }
    }
    /// Record only the IDs of the account and credential that can inspect a submitted job.
    pub(super) fn job_reader(&self) -> Option<(Uuid, Uuid)> {
        let account = self.dashboard.as_ref()?;
        (self.manual && self.allows("ops_jobs_detail"))
            .then_some((account.id, account.credential))
    }
    pub(super) fn origin(&self, operation: &str) -> Option<(Uuid, Uuid, String)> {
        let account = self.dashboard.as_ref()?;
        self.allows(operation)
            .then(|| (account.id, account.credential, account.subject.clone()))
    }
    pub(super) fn connection(&self) -> Result<&Machine, Error> {
        self.dashboard
            .as_ref()
            .ok_or_else(|| Error::forbidden("Dashboard access was withdrawn."))
    }

    /// A receiver can check an existing grant for one operation, never mint the
    /// next one. Only the executor attaches an outbound endpoint.
    pub(super) fn accept(mut self, machine: Machine, op: &str) -> Result<Self, Error> {
        self.dashboard = Some(machine);
        if !self.allows(op) {
            return Err(Error::forbidden(
                "This run no longer permits the operation.",
            ));
        }
        Ok(self)
    }

    pub(super) fn endpoint(&self) -> Result<&homelab_mcp_client::Endpoint, Error> {
        self.endpoint
            .as_ref()
            .ok_or_else(|| Error::forbidden("The dashboard connection is unavailable."))
    }
    pub(crate) fn has_grant(&self, grant: &str) -> bool {
        if self.reviewing_knowledge {
            return matches!(
                grant,
                "mira:knowledge:read" | "tasks:read" | "mira:reports:read"
            );
        }
        if self.reminder {
            return grant == "calendar:read";
        }
        match grant {
            "mira:observations:read" => self.manual || self.report,
            "tasks:read" | "mira:runs:read" | "mira:reports:read" => true,
            "mira:memory:read" => self.memory,
            "mira:knowledge:read" => self.knowledge,
            "mira:automations:read" => self.manual || self.report || self.assessment,
            "calendar:read" | "mira:skills:read" => self.contextual,
            _ => {
                grant.ends_with(":read")
                    && (self.manual || self.report)
                    && self.dashboard.as_ref().is_some_and(|m| m.has_grant(grant))
            }
        }
    }
    pub(in crate::mira) async fn load(
        pool: &PgPool,
        claim: &super::executor::leases::Claim,
    ) -> Result<Self, Error> {
        Self::current(pool, claim.id, claim.token, true)
            .await?
            .for_session(claim.knowledge_review, claim.peer.clone())
    }
    pub(super) async fn recheck(
        &self,
        db: &mut sqlx::PgConnection,
    ) -> Result<Self, Error> {
        Self::in_connection(db, self.id, self.lease)
            .await?
            .for_session(self.reviewing_knowledge, self.partner.clone())
    }
    pub(super) async fn check_lease(
        pool: &PgPool,
        id: Uuid,
        lease: Uuid,
    ) -> Result<(), Error> {
        Self::current(pool, id, lease, false).await.map(drop)
    }
    /// Check the original identity after reading a result without charging a second API request.
    pub(crate) async fn refresh_for(
        &self,
        pool: &PgPool,
        operation: &str,
    ) -> Result<Self, Error> {
        // Recheck the connected account before returning linked conversation
        // names, automatic windows or infrastructure targets on schedules.
        let dashboard = super::dashboard::operation(operation)
            || super::operator::handles(operation)
            || super::operator::read_grant(operation).is_some()
            || super::record_delete::action(operation).is_some()
            || operation == "mira_history_titles"
            || matches!(
                operation,
                super::operations::PUBLISH
                    | super::operations::PROPOSE
                    | super::operations::backup::BACKUP
                    | "mira_dashboard_state"
                    | "mira_work_results"
                    | "mira_runs_list"
                    | "calendar.list"
                    | "calendar.get"
                    | "mira_automations_list"
            );
        self.refresh(pool, dashboard).await
    }
    /// The run's authority as it stands now, with its dashboard account's grants read
    /// again when `dashboard`; otherwise the refreshed run holds no dashboard grants.
    pub(crate) async fn refresh(
        &self,
        pool: &PgPool,
        dashboard: bool,
    ) -> Result<Self, Error> {
        let mut now = Self::current(pool, self.id, self.lease, false).await?;
        if dashboard
            && (now.manual || now.report)
            && now.owner == self.owner
            && let Some(account) = &self.dashboard
        {
            now.endpoint = self.endpoint.clone();
            now.dashboard = super::dashboard::profile::current(
                &mut *pool.acquire().await?,
                &self.owner,
                account.id,
                account.credential,
            )
            .await?
            .filter(|fresh| fresh.subject == account.subject)
            .map(|fresh| fresh.within(account.capabilities()));
        }
        now.for_session(self.reviewing_knowledge, self.partner.clone())
    }
    async fn current(
        pool: &PgPool,
        id: Uuid,
        lease: Uuid,
        inspect_dashboard: bool,
    ) -> Result<Self, Error> {
        let mut run = Self::in_connection(&mut *pool.acquire().await?, id, lease).await?;
        if inspect_dashboard && (run.manual || run.report) {
            (run.endpoint, run.dashboard) =
                dashboard_access(pool, &run.owner).await.unzip();
        }
        Ok(run)
    }
    /// Recheck the same limits under the write transaction's control locks.
    /// This grants no dashboard access and never checks out a second connection.
    pub(super) async fn in_connection(
        db: &mut sqlx::PgConnection,
        id: Uuid,
        lease: Uuid,
    ) -> Result<Self, Error> {
        // The conversations the run's work comes from: its own, and each that delegated to
        // the one before, up to the operator's. A delegated run recalls and changes no more
        // than every conversation above it allows, and works only while every run that passed
        // the work on still stands: none stopped, archived or deleted, each above the
        // operator's still working, so revoking the top ends every level at once. A run
        // that continues from an assignment's answer is bounded by that assignment's
        // conversations as well, and ends when any of them is archived or deleted.
        let row=sqlx::query(concat!(authority_limits!(),"            SELECT r.owner,r.conversation_id,r.manual,
            (original.speech_id IS NOT NULL OR EXISTS(
                SELECT FROM limits l JOIN mira_runs parent ON parent.id=l.parent_run_id AND parent.owner=l.owner
                JOIN mira_messages request ON request.id=parent.user_message_id AND request.conversation_id=parent.conversation_id
                WHERE request.speech_id IS NOT NULL
            ) OR EXISTS(
                SELECT FROM (SELECT r.id UNION ALL SELECT parent_run_id FROM limits) source
                JOIN mira_chat_inputs i ON i.run_id=source.id AND i.owner=r.owner
                JOIN mira_messages m ON m.id=i.id AND m.conversation_id=i.conversation_id
                WHERE i.state='delivered' AND m.speech_id IS NOT NULL
            )) AS from_call,r.task_id,r.automation_id,r.automation_kind,r.budget_seconds,
            EXISTS(SELECT FROM mira_messages input WHERE input.id=r.user_message_id
              AND input.conversation_id=r.conversation_id AND jsonb_typeof(input.work_context->'investigation')='object') AS investigation,
            (SELECT s.version FROM mira_switches s JOIN mira_switches m ON m.owner=s.owner
                AND m.key='integration:agentmail' AND m.enabled AND m.binding_hash=s.binding_hash
                WHERE s.owner=r.owner AND s.key=$3 AND s.enabled AND s.changed_at<=r.created_at) AS mail_management,
            CASE WHEN r.automation_id IS NOT NULL THEN (
                SELECT min(e.reference) FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id
                WHERE (d.run_id=r.id OR d.run_id IN (SELECT parent_run_id FROM chain))
                    AND d.automation_id=r.automation_id AND d.state='dispatched'
                    AND e.owner=r.owner AND e.kind='agentmail' HAVING count(*)=1
            ) END AS mail_event,
            CASE WHEN r.automation_id IS NOT NULL THEN (
                SELECT jsonb_build_array(a.mail_scope,coalesce(r.mail_scope,'none')) ||
                    coalesce((SELECT jsonb_agg(coalesce(p.mail_scope,'none')) FROM limits l
                        JOIN mira_runs p ON p.id=l.parent_run_id AND p.owner=l.owner),'[]'::jsonb)
                FROM mira_automations a WHERE a.id=r.automation_id AND a.owner=r.owner
            ) END AS mail_scopes,
            EXISTS(SELECT 1 FROM mira_automations a WHERE a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL
                AND a.kind='memory' AND r.automation_kind=a.kind AND r.task_id IS NULL AND a.settings->>'useMemory' IS DISTINCT FROM 'false') AS memory_upkeep,
            (NOT EXISTS(SELECT FROM mira_event_deliveries d WHERE d.run_id=r.id)
                AND EXISTS(SELECT FROM mira_automations a WHERE a.id=r.automation_id AND a.owner=r.owner
                    AND a.kind='memory' AND a.schedule->>'kind'='daily')) AS daily_upkeep,
            EXISTS(SELECT 1 FROM mira_calendar_events e WHERE e.mira_reminder_run_id=r.id AND e.owner=r.owner) AS reminder,
            EXISTS(SELECT 1 FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id AND e.owner=r.owner
                WHERE d.run_id=coalesce(c.parent_run_id,r.id) AND d.automation_id=r.automation_id
                  AND e.kind IN ('task_changed','task_due')) AS assessment,
            (r.settings->>'useMemory' IS DISTINCT FROM 'false'
                AND NOT EXISTS(SELECT 1 FROM limits WHERE limits.settings->>'useMemory'='false')) AS memory,
            (coalesce(r.settings->>'useKnowledge',r.settings->>'useMemory') IS DISTINCT FROM 'false'
                AND NOT EXISTS(SELECT 1 FROM limits WHERE coalesce(limits.settings->>'useKnowledge',limits.settings->>'useMemory')='false')
                AND (r.automation_id IS NULL OR (
                    NOT EXISTS(SELECT FROM mira_automations a WHERE a.id=r.automation_id AND a.owner=r.owner
                        AND coalesce(a.settings->>'useKnowledge',a.settings->>'useMemory')='false')
                    AND NOT EXISTS(SELECT FROM mira_event_deliveries d JOIN mira_events e ON e.id=d.event_id
                        AND e.kind='chat_idle' AND e.owner=r.owner WHERE d.run_id=coalesce(c.parent_run_id,r.id) AND NOT EXISTS(
                            SELECT FROM mira_conversations src WHERE src.owner=r.owner AND src.id::text=split_part(e.source_key,':',1)
                            AND src.deleted_at IS NULL AND src.settings->>'useMemory' IS DISTINCT FROM 'false'
                            AND src.settings->>'useHistory' IS DISTINCT FROM 'false' AND src.settings->>'useKnowledge' IS DISTINCT FROM 'false'))))) AS knowledge,
            (r.settings->>'useHistory' IS DISTINCT FROM 'false'
                AND NOT EXISTS(SELECT 1 FROM limits WHERE limits.settings->>'useHistory'='false')) AS history,
            (c.parent_run_id IS NOT NULL OR r.ceiling_conversation_id IS NOT NULL) AS delegated,
            r.ceiling_conversation_id IS NOT NULL AS bounded,
            ((c.parent_run_id IS NOT NULL OR r.ceiling_conversation_id IS NOT NULL) AND ",changes_allowed!(),") AS working,
            (c.parent_run_id IS NOT NULL AND r.ceiling_conversation_id IS NULL AND NOT EXISTS(
                SELECT FROM chain c WHERE c.parent_run_id IS NOT NULL AND NOT ",assigned_editor!(),")) AS coding,
            (r.task_resumed OR r.task_auto_started) AS scheduled,
            (r.task_id IS NULL AND c.parent_run_id IS NULL) AS conversing,
            c.channel_id IS NOT NULL AS threaded
            FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            JOIN mira_messages original ON original.id=r.user_message_id AND original.conversation_id=c.id
            WHERE r.id=$1 AND r.lease_token=$2 AND r.state='running' AND NOT r.cancel_requested AND r.lease_expires_at>clock_timestamp() AND c.deleted_at IS NULL AND c.archived_at IS NULL
            AND (r.automation_id IS NULL OR r.started_at+make_interval(secs=>r.budget_seconds)>clock_timestamp())
            AND (r.manual OR r.automation_id IS NOT NULL OR EXISTS(
                SELECT 1 FROM mira_calendar_events wake WHERE wake.owner=r.owner
                    AND wake.mira_reminder_run_id=r.id AND wake.mira_reminder_until>clock_timestamp()))
            AND NOT EXISTS(SELECT 1 FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at))
            AND ((r.manual AND NOT r.task_resumed) OR NOT EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=r.owner AND s.key='autonomy' AND NOT s.enabled))
            AND ",standing_limits!(),"
            AND (r.automation_id IS NULL OR EXISTS(SELECT 1 FROM mira_automations a WHERE a.owner=r.owner AND a.id=r.automation_id AND a.kind=r.automation_kind AND a.deleted_at IS NULL
              AND (r.manual OR EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='automation:'||a.id::text AND s.enabled))
              AND (a.schedule->>'event' IS DISTINCT FROM 'agentmail' OR EXISTS(SELECT 1 FROM mira_switches s WHERE s.owner=a.owner AND s.key='integration:agentmail' AND s.enabled))))"))
            .bind(id).bind(lease).bind(inbox::organize::CONTROL)
        .fetch_optional(db).await?.ok_or_else(||Error::forbidden("This Mira run no longer has an active lease or permission."))?;
        let owner: String = row.get("owner");
        let automated = row.get::<Option<Uuid>, _>("automation_id").is_some();
        let mail_scope = if automated {
            let sqlx::types::Json(scopes): sqlx::types::Json<Vec<MailScope>> =
                row.try_get("mail_scopes")?;
            scopes
                .into_iter()
                .fold(MailScope::Inbox, MailScope::intersect)
        } else {
            MailScope::Inbox
        };
        let kind = row.get::<Option<String>, _>("automation_kind");
        let reminder: bool = row.get("reminder");
        let assessment: bool = row.get("assessment");
        let report = automated
            && !assessment
            && matches!(kind.as_deref(), Some("brief" | "summary"));
        let manual =
            row.get::<bool, _>("manual") && !automated && !reminder && !assessment;
        let contextual = !assessment;
        let repository_skills_only = automated
            && !assessment
            && !reminder
            && (kind.is_none() || kind.as_deref() == Some("improvement"));
        let recall = contextual && !reminder && !repository_skills_only;
        let upkeep = kind.as_deref() == Some("memory");
        let memory = recall
            && row.get::<bool, _>("memory")
            && (!upkeep || row.get::<bool, _>("memory_upkeep"));
        let knowledge = recall && row.get::<bool, _>("knowledge");
        Ok(Self {
            chat: row.get("conversation_id"),
            recall,
            history: recall && row.get("history"),
            from_call: row.get("from_call"),
            direct_chat: manual
                && row.get::<bool, _>("conversing")
                && !row.get::<bool, _>("threaded")
                && !row.get::<bool, _>("scheduled")
                && !row.get::<bool, _>("delegated"),
            browser: manual && row.get::<Option<Uuid>, _>("task_id").is_none(),
            owner,
            id,
            lease,
            manual,
            mail_management: row.get("mail_management"),
            mail_event: row.get("mail_event"),
            mail_scope,
            report,
            brief: report && kind.as_deref() == Some("brief"),
            scheduled_flow: if automated
                && !row.get::<bool, _>("delegated")
                && row.get::<bool, _>("investigation")
            {
                Some(ScheduledFlow {
                    id: row.try_get("automation_id")?,
                    kind: row.try_get("automation_kind")?,
                    budget: row.get("budget_seconds"),
                    manual: row.get("manual"),
                })
            } else {
                None
            },
            improvement: automated
                && !assessment
                && !reminder
                && kind.as_deref() == Some("improvement")
                && row.get::<Option<Uuid>, _>("task_id").is_none(),
            optional_report: automated
                && matches!(kind.as_deref(), Some("custom" | "improvement")),
            contextual,
            repository_skills_only,
            assessment,
            reminder,
            memory,
            knowledge: knowledge && !upkeep,
            delegated: row.get("delegated"),
            bounded: row.get("bounded"),
            working: !automated && row.get("working"),
            coding: !automated && row.get("coding"),
            passes: manual
                && row.get::<bool, _>("threaded")
                && !row.get::<bool, _>("scheduled")
                && !row.get::<bool, _>("bounded"),
            reacts: manual && row.get::<bool, _>("conversing"),
            memory_upkeep: upkeep && memory,
            daily_knowledge: upkeep
                && memory
                && knowledge
                && row.get::<bool, _>("daily_upkeep")
                && !row.get::<bool, _>("delegated")
                && !manual,
            reviewing_knowledge: false,
            partner: None,
            dashboard: None,
            endpoint: None,
        })
    }
}

fn can_propose_restart(m: &Machine) -> bool {
    m.has_grant("updates:read")
        && m.has_grant("maintenance:restart")
        && m.has_grant("jobs:run")
}

/// Confirmation authorizes the exact proposal, never a replacement connection.
pub(super) async fn check_proposal(
    db: &mut sqlx::PgConnection,
    owner: &str,
    run: Uuid,
    (account, credential, subject): (Uuid, Uuid, String),
    operation: &str,
) -> Result<(), Error> {
    if still_authorized(db, run).await?
        && let Some(machine) =
            super::dashboard::profile::locked(db, owner, account, credential).await?
        && machine.subject == subject
        && match operation {
            super::operations::backup::BACKUP => {
                super::operations::backup::permitted(&machine)
            }
            super::operations::PROPOSE => can_propose_restart(&machine),
            _ => false,
        }
    {
        return Ok(());
    }
    Err(Error::forbidden(
        "The original run or dashboard access no longer permits this proposal.",
    ))
}

fn passes_delegation(operation: &str, working: bool, coding: bool, reacts: bool) -> bool {
    delegated_read(operation)
        || working && delegated_change(operation)
        || coding && delegated_code(operation)
        || matches!(operation, "mira_agents_delegate" | "mira_wait")
        || reacts && operation == super::reactions::TOOL
}

/// What a delegated run may change when its agent is allowed to: the operator's own
/// records, including reversible labels on received mail. Only the run's own
/// comments can be deleted. Editing in the code workspace the asking run has open
/// is a consent of its own. Files, memory, publishing, sending, approvals, the browser
/// and capturing the workspace's edits stay with the run that delegated.
fn delegated_change(op: &str) -> bool {
    matches!(
        op,
        super::operations::backup::BACKUP
            | inbox::organize::PROPOSE
            | inbox::organize::MANAGE
            | "tasks.create"
            | "tasks.update"
            | "tasks.addProgress"
            | "tasks.changeProgress"
            | "calendar.create"
            | "calendar.update"
            | "mira_reports_create"
            | super::knowledge::CONTRIBUTE
    )
}

/// What a delegated run may use in the code workspace when its agent is one the operator
/// lets edit code. The workspace is the asking run's and stays open only while that run
/// works, which the workspace grant checks. Tools for working in it belong here.
fn delegated_code(op: &str) -> bool {
    op == "mira_code_workspace_open" || crate::mira::runtime::workspace::is_tool(op)
}

/// Parent authorization is checked separately. Only product reads can cross the delegation boundary.
pub(in crate::mira) fn delegated_read(op: &str) -> bool {
    if inbox::handles(op)
        || super::github::handles(op)
        || super::integration_records::conversation::handles(op)
    {
        return true;
    }
    if crate::ops::grant(op).is_some() {
        return super::dashboard::report(op);
    }
    if let Some(grant) = super::grant(op) {
        return grant.ends_with(":read");
    }
    matches!(
        op,
        "mira_attachment_read"
            | "mira_work_results"
            | "mira_browser_wait"
            | "tasks.list"
            | "tasks.read"
            | "tasks.progress"
            | "tasks.references"
            | "calendar.list"
            | "calendar.get"
    )
}

/// Keep scheduled observations and tool invocation on the same live account.
pub(super) async fn dashboard_access(
    pool: &PgPool,
    owner: &str,
) -> Option<(homelab_mcp_client::Endpoint, Machine)> {
    if std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER")
        .ok()
        .as_deref()
        != Some(owner)
    {
        return None;
    }
    let origin = std::env::var("HOMELAB_MIRA_DASHBOARD_ORIGIN").ok()?;
    let client = homelab_mcp_client::Endpoint::new(&origin).ok()?;
    let machine = super::dashboard::profile::configured(pool, owner).await?;
    Some((client, machine))
}
