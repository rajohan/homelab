//! Mail visibility belongs to the schedule. Model settings, task prompts and
//! event identifiers supplied by the model cannot grant access to a mailbox.
use super::{
    Definition, Error, Kind,
    schedule::{Event, MiraSchedule, Trigger},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(in crate::mira) enum MailScope {
    None,
    Counts,
    Message,
    Thread,
    Inbox,
}

impl MailScope {
    pub(in crate::mira) fn event_only(self) -> bool {
        matches!(self, Self::Message | Self::Thread)
    }

    // A count across the entire mailbox cannot be derived from a single
    // message or thread. Only full inbox access includes both dimensions.
    pub(in crate::mira) fn intersect(self, other: Self) -> Self {
        match (self, other) {
            (Self::Inbox, x) | (x, Self::Inbox) => x,
            (Self::Thread, Self::Message) | (Self::Message, Self::Thread) => {
                Self::Message
            }
            (x, y) if x == y => x,
            _ => Self::None,
        }
    }

    pub(super) fn value(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Counts => "counts",
            Self::Message => "message",
            Self::Thread => "thread",
            Self::Inbox => "inbox",
        }
    }
}

impl Definition {
    pub(super) fn mail(&self, previous: Option<MailScope>) -> Result<MailScope, Error> {
        use MailScope::*;
        let incoming = matches!(
            self.schedule,
            MiraSchedule::Trigger(Trigger::Event {
                event: Event::Agentmail,
                ..
            })
        );
        let valid = |scope: MailScope| match self.kind {
            Kind::Improvement => scope == None,
            Kind::Brief => matches!(scope, None | Counts),
            _ => incoming || !scope.event_only(),
        };
        if let Some(scope) = self.mail_scope {
            return valid(scope).then_some(scope).ok_or_else(|| {
                Error::bad("Choose mail access supported by this schedule.")
            });
        }
        if let Some(old) = previous {
            // Omission on an edit may never enable mail. Incompatible edits
            // must select a replacement explicitly.
            return valid(old)
                .then_some(old)
                .ok_or_else(|| Error::bad("Choose mail access for the new schedule."));
        }
        Ok(match self.kind {
            Kind::Brief => Counts,
            Kind::Improvement => None,
            _ if incoming => Message,
            _ => None,
        })
    }
}
