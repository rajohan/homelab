//! One rule evaluator for synthetic probes and fresh dashboard observations.
use super::{preview::Outcome, schedule::Event, *};

#[derive(
    Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, PartialOrd, Ord,
)]
#[serde(rename_all = "lowercase")]
pub(super) enum Severity {
    Info,
    Warning,
    Error,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Conditions {
    /// Exact host, source or resource name. Empty matches the whole permitted inventory.
    #[schemars(length(max = 160))]
    pub target: String,
    pub minimum_severity: Option<Severity>,
    #[schemars(range(min = 1, max = 100))]
    pub threshold_percent: Option<u8>,
    #[schemars(range(max = 720))]
    pub delay_minutes: u16,
    #[schemars(range(max = 1440))]
    pub cooldown_minutes: u16,
    /// Pinned operator selection. A newer recipe requires an explicit re-selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<Versioned>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Probe {
    #[schemars(length(max = 160))]
    pub target: String,
    pub severity: Option<Severity>,
    #[schemars(range(max = 100))]
    pub used_percent: Option<u8>,
    /// Simulate the condition clearing while waiting for the delay.
    pub cleared: bool,
}

impl Event {
    pub(super) fn operation(self) -> Option<&'static str> {
        Some(match self {
            Self::IncidentOpened | Self::IncidentResolved => "ops_alerts_list",
            Self::JobFailed => "ops_jobs_list",
            Self::ApplicationUnhealthy | Self::StorageThreshold => {
                "ops_infrastructure_inventory"
            }
            Self::BackupFailed => "ops_backups_inventory",
            Self::SecurityUpdate => "ops_updates_list",
            Self::ConfigurationDrift => "ops_updates_configuration",
            Self::Agentmail
            | Self::CloudflareChanged
            | Self::DocumentationApproved
            | Self::ChatIdle
            | Self::TaskChanged
            | Self::TaskDue => {
                return None;
            }
        })
    }
    pub(super) fn watches_state(self) -> bool {
        !matches!(self, Self::IncidentResolved | Self::JobFailed)
    }

    pub(super) fn validate(self, conditions: Option<&Conditions>) -> Result<(), Error> {
        let Some(c) = conditions else {
            return if self.operation().is_none() {
                Ok(())
            } else {
                Err(Error::bad("Set the conditions for this trigger."))
            };
        };
        if self.operation().is_none()
            || c.target.trim() != c.target
            || c.target.chars().count() > 160
            || c.target.chars().any(char::is_control)
            || c.minimum_severity.is_some()
                && !matches!(self, Self::IncidentOpened | Self::IncidentResolved)
            || c.threshold_percent.is_some() != (self == Self::StorageThreshold)
            || c.threshold_percent.is_some_and(|n| !(1..=100).contains(&n))
            || c.delay_minutes > 720
            || c.cooldown_minutes > 1440
            || c.flow.is_some_and(|p| p.version < 1)
        {
            return Err(Error::bad("Check the trigger scope, limits and delay."));
        }
        Ok(())
    }
}
impl Conditions {
    pub(super) fn evaluate(
        &self,
        names: &[&str],
        severity: Option<Severity>,
        used: Option<f64>,
        at: DateTime<Utc>,
    ) -> Outcome {
        if !self.target.is_empty()
            && !names.iter().any(|n| n.eq_ignore_ascii_case(&self.target))
        {
            return Outcome::skipped("The resource is outside this trigger's scope.");
        }
        if self.minimum_severity.is_some() && severity < self.minimum_severity {
            return Outcome::skipped("The severity is below the selected minimum.");
        }
        if let Some(threshold) = self.threshold_percent
            && used.is_none_or(|n| !n.is_finite() || n < f64::from(threshold))
        {
            return Outcome::skipped(
                "The reported usage is below the storage threshold.",
            );
        }
        Outcome::matches(
            "This observation meets the trigger conditions.",
            at + chrono::Duration::minutes(i64::from(self.delay_minutes)),
        )
    }
    pub(super) fn probe(
        &self,
        event: Event,
        sample: Probe,
        at: DateTime<Utc>,
    ) -> Result<Outcome, Error> {
        if sample.target.chars().count() > 160
            || sample.used_percent.is_some_and(|p| p > 100)
        {
            return Err(Error::bad("Check the sample name and usage."));
        }
        let matched = self.evaluate(
            &[sample.target.trim()],
            sample.severity,
            sample.used_percent.map(f64::from),
            at,
        );
        Ok(
            if matched.matched && sample.cleared && event.watches_state() {
                Outcome::skipped("The condition cleared before dispatch.")
            } else {
                matched
            },
        )
    }
}
