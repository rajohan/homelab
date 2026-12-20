use super::{
    control::{Intent, Operation},
    docker::{Docker, Member},
    *,
};
use crate::ops::runtime::claims::Claim;
use futures_util::TryStreamExt;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
enum Condition {
    Started,
    Healthy,
    Completed,
    Ready,
}
impl Condition {
    fn met(self, m: &Member) -> bool {
        let running = m.app.state == "running";
        match self {
            Self::Started => running,
            Self::Healthy => running && m.app.health.as_deref() == Some("healthy"),
            Self::Completed => m.app.state == "exited" && m.exit_code == 0,
            Self::Ready => {
                running && m.app.health.as_deref().is_none_or(|h| h == "healthy")
            }
        }
    }
}
impl Member {
    fn stopped(&self) -> bool {
        matches!(self.app.state.as_str(), "exited" | "created")
    }
    fn container_id(&self) -> &str {
        &self.app.container_id
    }
    fn providers(&self) -> Result<&[String], Error> {
        let ids = self.app.namespace_parents.as_deref().unwrap_or_default();
        if ids.iter().all(|s| sha(s)) {
            Ok(ids)
        } else {
            Err(changed())
        }
    }
    fn dependencies<'a>(
        &self,
        inventory: &'a [Member],
    ) -> Result<Vec<(&'a Member, Condition)>, Error> {
        let mut edges = vec![];
        for id in self.providers()? {
            let provider = inventory
                .iter()
                .find(|m| m.container_id() == id && m.app.project == self.app.project)
                .ok_or_else(changed)?;
            edges.push((provider, Condition::Ready));
        }
        for label in self.depends_on.split(',').filter(|s| !s.is_empty()) {
            let mut parts = label.split(':');
            let service = parts.next().filter(|s| !s.is_empty()).ok_or_else(changed)?;
            let condition = match parts.next() {
                Some("service_started") => Condition::Started,
                Some("service_healthy") => Condition::Healthy,
                Some("service_completed_successfully") => Condition::Completed,
                _ => return Err(changed()),
            };
            let before = edges.len();
            edges.extend(
                inventory
                    .iter()
                    .filter(|m| {
                        m.app.project == self.app.project
                            && m.service.as_deref() == Some(service)
                    })
                    .map(|m| (m, condition)),
            );
            if edges.len() == before {
                return Err(changed());
            }
        }
        Ok(edges)
    }
}
fn changed() -> Error {
    Error::precondition(
        "Application state or dependencies changed. Refresh and confirm the affected selection again.",
    )
}
fn scope<'a>(inventory: &'a [Member], intent: &Intent) -> Result<Vec<&'a Member>, Error> {
    let rows = select(inventory.iter().map(|m| &m.app), intent.selection.select())?;
    if revision(&rows, intent.selection.select()) != intent.revision {
        return Err(changed());
    }
    rows.iter()
        .map(|a| {
            inventory
                .iter()
                .find(|m| m.container_id() == a.container_id)
                .ok_or_else(changed)
        })
        .collect()
}
struct Plan<'a> {
    ordered: Vec<&'a Member>,
    edges: BTreeMap<&'a str, Vec<(&'a Member, Condition)>>,
    completed: HashSet<&'a str>,
    // A restart or stop keeps previously stopped consumers stopped.
    untouched: HashSet<&'a str>,
    coordinated: bool,
}
impl<'a> Plan<'a> {
    fn new(inventory: &'a [Member], intent: &Intent) -> Result<Self, Error> {
        let rows = scope(inventory, intent)?;
        let (project, root) = match intent.selection.select() {
            Selection::Project(_) => (true, None),
            Selection::Container(id) => (false, Some(id)),
        };
        let coordinated = project || rows.len() > 1;
        let ids: HashSet<_> = rows.iter().map(|m| m.container_id()).collect();
        let untouched = rows
            .iter()
            .filter(|m| {
                !project
                    && intent.operation != Operation::Start
                    && root != Some(m.container_id())
                    && m.stopped()
            })
            .map(|m| m.container_id())
            .collect();
        let mut edges = BTreeMap::new();
        let mut completed = HashSet::new();
        for m in &rows {
            let deps = if coordinated || intent.operation != Operation::Stop {
                m.dependencies(inventory)?
            } else {
                vec![]
            };
            if project {
                completed.extend(
                    deps.iter()
                        .filter(|(_, c)| *c == Condition::Completed)
                        .map(|(m, _)| m.container_id()),
                );
            }
            if intent.operation == Operation::Start
                && !m.stopped()
                && m.providers()?.iter().any(|p| {
                    rows.iter()
                        .any(|r| r.container_id() == p && r.app.state != "running")
                })
            {
                return Err(changed());
            }
            edges.insert(m.container_id(), deps);
        }
        let mut ordered = vec![];
        let mut ready = HashSet::new();
        while ordered.len() < rows.len() {
            let next = rows
                .iter()
                .copied()
                .find(|m| {
                    !ready.contains(m.container_id())
                        && edges[m.container_id()].iter().all(|(dep, _)| {
                            !ids.contains(dep.container_id())
                                || ready.contains(dep.container_id())
                        })
                })
                .ok_or_else(changed)?;
            ready.insert(next.container_id());
            ordered.push(next);
        }
        Ok(Self {
            ordered,
            edges,
            completed,
            untouched,
            coordinated,
        })
    }
    fn final_condition(&self, m: &Member) -> Condition {
        if self.completed.contains(m.container_id()) {
            Condition::Completed
        } else {
            Condition::Ready
        }
    }
}

struct Action<'a> {
    db: &'a PgPool,
    claim: &'a Claim,
    docker: &'a Docker<'a>,
    intent: &'a Intent,
    plan: Plan<'a>,
    initial: HashSet<&'a str>,
    mutated: HashSet<String>,
}
impl Action<'_> {
    async fn membership(&self) -> Result<(), Error> {
        let ids = self.docker.list().await?;
        if self
            .plan
            .ordered
            .iter()
            .any(|m| !ids.iter().any(|id| id == m.container_id()))
        {
            return Err(changed());
        }
        let mut extra = vec![];
        for id in ids.iter().filter(|id| !self.initial.contains(id.as_str())) {
            match self.docker.member(id).await {
                Ok(m) => extra.push(m),
                Err(e) => {
                    if self.docker.list().await?.contains(id) {
                        return Err(e);
                    }
                }
            }
        }
        let selected = select(
            self.plan
                .ordered
                .iter()
                .map(|m| &m.app)
                .chain(extra.iter().map(|m| &m.app)),
            self.intent.selection.select(),
        )?;
        if selected.len() != self.plan.ordered.len() {
            return Err(changed());
        }
        Ok(())
    }
    async fn apply(&mut self, m: &Member, op: Operation) -> Result<(), Error> {
        let current = self.docker.member(m.container_id()).await?;
        if !self.mutated.contains(m.container_id())
            && current.app.revision != m.app.revision
        {
            return Err(changed());
        }
        self.membership().await?;
        for r in &self.plan.ordered {
            if self.plan.untouched.contains(r.container_id())
                && self.docker.member(r.container_id()).await?.app.revision
                    != r.app.revision
            {
                return Err(changed());
            }
        }
        let verb = match op {
            Operation::Start => "Starting",
            Operation::Stop => "Stopping",
            Operation::Restart => "Restarting",
        };
        self.claim
            .progress(
                self.db,
                &format!(
                    "{verb} {}.",
                    m.app.container_name.chars().take(100).collect::<String>()
                ),
            )
            .await?;
        if self.mutated.is_empty() && op != Operation::Start {
            let services = self
                .plan
                .ordered
                .iter()
                .filter(|entry| !self.plan.untouched.contains(entry.container_id()))
                .map(|entry| entry.app.name.as_str());
            let action = if self.intent.operation == Operation::Restart {
                "Restart"
            } else {
                "Stop"
            };
            let title = if self.plan.ordered.len() == 1 {
                format!("{action} {}", m.app.name)
            } else {
                format!("{action} applications on {}", self.intent.host)
            };
            let impact = crate::calendar::automatic::Interruption::services(
                title,
                &self.intent.host,
                services,
                i64::from(self.claim.timeout_ms) / 1000,
            );
            self.claim.maintenance(self.db, impact).await?;
        }
        self.docker.act(m.container_id(), op).await?;
        self.mutated.insert(m.container_id().to_owned());
        Ok(())
    }
    async fn wait(&self, member: &Member, condition: Condition) -> Result<(), Error> {
        let label = match condition {
            Condition::Healthy => "become healthy",
            Condition::Completed => "complete successfully",
            Condition::Started => "start",
            Condition::Ready => "reach its ready state",
        };
        self.claim
            .progress(
                self.db,
                &format!(
                    "Waiting for {} to {label}.",
                    member
                        .app
                        .container_name
                        .chars()
                        .take(100)
                        .collect::<String>()
                ),
            )
            .await?;
        loop {
            let now = self.docker.member(member.container_id()).await?;
            if condition.met(&now) {
                return Ok(());
            }
            if matches!(now.app.state.as_str(), "exited" | "dead" | "paused")
                || (condition == Condition::Healthy && now.app.health.is_none())
                || (matches!(condition, Condition::Healthy | Condition::Ready)
                    && now.app.health.as_deref() == Some("unhealthy"))
            {
                return Err(Error::precondition(
                    "An application did not reach its required state.",
                ));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
    async fn run(&mut self) -> Result<(), Error> {
        let op = self.intent.operation;
        let ordered = self.plan.ordered.clone();
        let starts: HashSet<_> = ordered
            .iter()
            .filter(|r| !self.plan.untouched.contains(r.container_id()))
            .map(|r| r.container_id())
            .collect();
        if op != Operation::Stop {
            for m in ordered.iter().filter(|m| starts.contains(m.container_id())) {
                for (dep, c) in &self.plan.edges[m.container_id()] {
                    if !starts.contains(dep.container_id()) {
                        self.wait(dep, *c).await?;
                    }
                }
            }
        }
        if op == Operation::Stop || (op == Operation::Restart && self.plan.coordinated) {
            for m in ordered.iter().rev() {
                if !self.plan.untouched.contains(m.container_id()) {
                    self.apply(m, Operation::Stop).await?;
                }
            }
        }
        if op != Operation::Stop {
            let verb = if self.plan.coordinated {
                Operation::Start
            } else {
                op
            };
            for m in ordered.iter().filter(|m| starts.contains(m.container_id())) {
                for (dep, c) in &self.plan.edges[m.container_id()] {
                    self.wait(dep, *c).await?;
                }
                self.apply(m, verb).await?;
            }
            for m in ordered.iter().filter(|m| starts.contains(m.container_id())) {
                self.wait(m, self.plan.final_condition(m)).await?;
            }
        }
        self.membership().await?;
        let ids = ordered
            .iter()
            .map(|m| m.container_id().to_owned())
            .collect();
        let mut checked = self.docker.members(ids);
        while let Some(current) = checked.try_next().await? {
            let ok = if op == Operation::Stop
                || self.plan.untouched.contains(current.container_id())
            {
                current.stopped()
            } else {
                self.plan.final_condition(&current).met(&current)
            };
            if !ok {
                return Err(changed());
            }
        }
        self.claim
            .summary("All selected containers reached the requested state.")
    }
}
pub(super) async fn perform(
    db: &PgPool,
    claim: &Claim,
    docker: &Docker<'_>,
    intent: &Intent,
) -> Result<(), Error> {
    claim
        .progress(
            db,
            "Checking the selected containers and their current state.",
        )
        .await?;
    let inventory: Vec<Member> =
        docker.members(docker.list().await?).try_collect().await?;
    let plan = Plan::new(&inventory, intent)?;
    Action {
        db,
        claim,
        docker,
        intent,
        plan,
        initial: inventory.iter().map(Member::container_id).collect(),
        mutated: HashSet::new(),
    }
    .run()
    .await
}
