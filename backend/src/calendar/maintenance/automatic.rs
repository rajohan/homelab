//! Record an interruption in the transaction which authorizes dispatch.
//! A worker never uses a calendar entry as permission to start an operation.
use super::{Scope, Services, Target, eligible_rules};
use crate::Error;
use sqlx::{Postgres, Transaction, types::Json};
use std::{collections::BTreeSet, time::Duration};
use uuid::Uuid;

pub(crate) enum Work {
    Job(Uuid),
    Restart(Uuid),
    Deployment(Uuid),
    Automation(Uuid),
}

pub(crate) struct Interruption {
    title: String,
    scope: Scope,
    seconds: i64,
    min_remaining: Duration,
    // Only a host restart has a known impact on the collectors themselves.
    restart: bool,
    physical: bool,
}

impl Interruption {
    pub(crate) fn host(title: String, host: &str, seconds: i64) -> Self {
        Self {
            title,
            seconds,
            min_remaining: Duration::ZERO,
            scope: Scope {
                targets: vec![Target {
                    host: host.to_owned(),
                    services: Services::All,
                }],
                defer_rules: vec![],
            },
            restart: false,
            physical: false,
        }
    }

    pub(crate) fn services<'a>(
        title: String,
        host: &str,
        services: impl IntoIterator<Item = &'a str>,
        seconds: i64,
    ) -> Self {
        let names: BTreeSet<_> = services.into_iter().map(str::to_owned).collect();
        let mut impact = Self::host(title, host, seconds);
        impact.scope.targets[0].services = Services::Only(names.into_iter().collect());
        impact
    }

    pub(crate) fn restart(
        label: &str,
        host: &str,
        unit: Option<&str>,
        seconds: i64,
        physical: bool,
    ) -> Self {
        let title = format!("Restart {label}");
        if let Some(unit) = unit {
            return Self::services(title, host, [unit], seconds);
        }
        let mut impact = Self::host(title, host, seconds);
        impact.restart = true;
        impact.physical = physical;
        impact
    }

    // A later step of a batch needs enough time for its own host call.
    pub(crate) fn covering(mut self, minimum: Duration) -> Self {
        self.min_remaining = minimum;
        self
    }

    async fn resolve(&mut self, tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
        if self.physical {
            // Never infer that every known host runs on this hypervisor.
            let guests = sqlx::query_scalar::<_, String>(
                "SELECT DISTINCT guest->>'host' FROM operation_snapshots,
                 LATERAL jsonb_array_elements(value->'hosts') AS entries(guest)
                 WHERE key='infrastructure.inventory' AND guest->>'node'=$1
                   AND guest->>'kind' IN ('vm','container') AND guest->>'host'<>$1
                   AND guest->>'state'='healthy'
                   AND captured_at BETWEEN statement_timestamp()-interval '3 minutes' AND statement_timestamp()
                 ORDER BY 1"
            ).bind(&self.scope.targets[0].host).fetch_all(&mut **tx).await?;
            self.scope.targets.extend(
                guests
                    .into_iter()
                    .filter(|name| super::exact(name))
                    .take(super::MAX_HOSTS - 1)
                    .map(|host| Target {
                        host,
                        services: Services::All,
                    }),
            );
        }
        self.scope.validate()?;
        if self.restart {
            let eligible = eligible_rules(tx).await?;
            let mut candidates = BTreeSet::new();
            for target in &self.scope.targets {
                if target.host == "homeassistant" {
                    candidates.insert("HomeAssistantHostSensorsUnavailable");
                } else {
                    candidates.extend([
                        "ApplicationHealthReadFailed",
                        "HostHealthReadFailed",
                        "ResourceScrapeUnavailable",
                    ]);
                }
            }
            self.scope.defer_rules = candidates
                .into_iter()
                .filter(|name| eligible.contains(*name))
                .map(str::to_owned)
                .collect();
        }
        Ok(())
    }
}

impl Work {
    fn key(&self) -> String {
        match self {
            Self::Job(id) => format!("job:{id}"),
            Self::Restart(id) => format!("restart:{id}"),
            Self::Deployment(id) => format!("deployment:{id}"),
            Self::Automation(id) => format!("automation:{id}"),
        }
    }

    pub(crate) async fn start(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        mut impact: Interruption,
    ) -> Result<(), Error> {
        // Installations without a linked calendar cannot choose an arbitrary owner
        // from the most recent login, job submitter or service account.
        let Ok(owner) = std::env::var("HOMELAB_MIRA_DASHBOARD_OWNER") else {
            return Ok(());
        };
        if owner.trim().is_empty() {
            return Err(Error::precondition(
                "Configure the maintenance calendar owner.",
            ));
        }
        impact.resolve(tx).await?;
        self.open(tx, &owner, impact).await
    }

    pub(crate) async fn scheduled(
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
        owner: &str,
        title: String,
        scope: Scope,
        seconds: i32,
    ) -> Result<(), Error> {
        Self::Automation(id)
            .open(
                tx,
                owner,
                Interruption {
                    title,
                    scope,
                    seconds: seconds.into(),
                    min_remaining: Duration::ZERO,
                    restart: false,
                    physical: false,
                },
            )
            .await
    }

    async fn open(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        owner: &str,
        mut impact: Interruption,
    ) -> Result<(), Error> {
        let key = self.key();
        // Preserve an operator's or agent's plan, including the choice to
        // keep investigations on. Never extend, edit or close a borrowed window.
        let existing = sqlx::query_as::<_, (bool,Json<Scope>,bool)>(
            "SELECT maintenance_source IS NOT NULL,maintenance,
                    ends_at>=statement_timestamp()+make_interval(secs=>$3)
             FROM mira_calendar_events
             WHERE owner=$1 AND maintenance IS NOT NULL
               AND starts_at>statement_timestamp()-interval '12 hours' AND starts_at<=statement_timestamp()
               AND ends_at>statement_timestamp()
               AND (maintenance_source IS NULL OR maintenance_source=$2)"
        ).bind(owner).bind(&key).bind(impact.min_remaining.as_secs_f64()).fetch_all(&mut **tx).await?;
        let covered = existing
            .iter()
            .any(|(own, plan, _)| !own && plan.covers_targets(&impact.scope));
        // Consecutive packages may share the same scope. A wider host step
        // must not stay active while the next step touches just one service.
        if let Some((_, prior, enough_time)) = existing.iter().find(|(own, _, _)| *own) {
            if !covered && *enough_time && prior.targets == impact.scope.targets {
                return Ok(());
            }
            self.finish(tx).await?;
        }
        if covered {
            return Ok(());
        }
        // A node reboot may include a mix of planned and unplanned guests.
        // Never widen an explicit plan's deferrals for an overlapping host.
        if existing.iter().any(|(own, plan, _)| {
            !own && plan.targets.iter().any(|prior| {
                impact
                    .scope
                    .targets
                    .iter()
                    .any(|next| next.host == prior.host)
            })
        }) {
            impact.scope.defer_rules.clear();
        }
        let mut units = 0;
        impact.title = impact
            .title
            .chars()
            .take_while(|ch| {
                units += ch.len_utf16();
                units <= super::input::TITLE_MAX
            })
            .collect();
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO mira_calendar_events
                (id,owner,title,notes,location,all_day,starts_at,ends_at,created_by,maintenance,maintenance_source)
             SELECT $1,$2,$3,'','',false,at,at+make_interval(secs=>$4),'system',$5,$6
             FROM (SELECT date_trunc('milliseconds',clock_timestamp()) AS at) t"
        ).bind(id).bind(owner).bind(impact.title)
          .bind(impact.seconds.clamp(1,43200) as f64)
          .bind(Json(impact.scope)).bind(key).execute(&mut **tx).await?;
        crate::event_as(
            tx,
            owner,
            "system:maintenance",
            "calendar.created",
            &id.to_string(),
        )
        .await
    }

    pub(crate) async fn finish(
        &self,
        tx: &mut Transaction<'_, Postgres>,
    ) -> Result<(), Error> {
        // A manual edit clears maintenance_source. The configured owner may
        // have changed in the meantime, so use the owner of the original entry.
        let ended=sqlx::query_as::<_,(Uuid,String)>(
            "UPDATE mira_calendar_events SET version=version+1,
                ends_at=greatest(starts_at+interval '1 millisecond',date_trunc('milliseconds',clock_timestamp()))
             WHERE maintenance_source=$1 AND version=1 AND ends_at>clock_timestamp()
             RETURNING id,owner"
        ).bind(self.key()).fetch_all(&mut **tx).await?;
        for (id, owner) in ended {
            crate::event_as(
                tx,
                &owner,
                "system:maintenance",
                "calendar.updated",
                &id.to_string(),
            )
            .await?;
        }
        Ok(())
    }
}
