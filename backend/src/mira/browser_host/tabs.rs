use super::{lease::Lease, lost};
use crate::{
    Error,
    browser::{
        console,
        handoff::{Saved, address},
    },
};
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::{collections::HashMap, time::Duration};
use uuid::Uuid;

/// How long a browser nobody watches or uses stays before it sleeps.
const UNWATCHED: Duration = Duration::from_secs(30);
/// The same while its run is still working: long enough for Mira to think between actions.
const UNUSED: Duration = Duration::from_secs(600);

pub(super) struct Tabs {
    binding: Option<String>,
    restored: Vec<Option<String>>,
    loading: HashMap<Uuid, String>,
    pub(super) epoch: Option<Uuid>,
}
impl Tabs {
    pub async fn load(
        pool: &PgPool,
        l: &Lease,
        pc: Option<Uuid>,
    ) -> Result<(Self, Value), Error> {
        let binding = l.profile.map(|p| {
            format!(
                "{p}:{}:{}:{}",
                if pc.is_some() { "windows" } else { "server" },
                pc.unwrap_or(l.host),
                l.scope
            )
        });
        let mut grant = l.grant();
        let mut restored = vec![];
        let snapshot = if let Some(reopen) = &l.reopen {
            Some(reopen.clone())
        } else if let Some(key) = &binding {
            let saved:Option<Value>=sqlx::query_scalar("SELECT tabs FROM mira_browser_workspaces WHERE conversation_id=$1 AND host_binding=$2").bind(l.chat).bind(key).fetch_optional(pool).await?;
            saved.and_then(|s| serde_json::from_value::<Saved>(s).ok())
        } else {
            None
        };
        if let Some(mut s) = snapshot
            && (1..=8).contains(&s.urls.len())
            && s.selected < s.urls.len()
        {
            restored = s
                .urls
                .iter()
                .map(|v| v.as_deref().and_then(|u| address(u, &l.scope)))
                .collect();
            if l.initial != "about:blank" {
                if let Some(i) =
                    restored.iter().position(|v| v.as_ref() == Some(&l.initial))
                {
                    s.selected = i
                } else if restored.len() < 8 {
                    s.selected = restored.len();
                    restored.push(Some(l.initial.clone()))
                } else {
                    restored[s.selected] = Some(l.initial.clone())
                }
            }
            grant["restoredTabs"] = json!({"urls":restored,"selected":s.selected});
        }
        Ok((
            Self {
                binding,
                restored,
                loading: HashMap::new(),
                epoch: None,
            },
            grant,
        ))
    }
    /// Persist only the scoped origin and a non-sensitive path. The foreground tab can still be loading.
    pub async fn checkpoint(
        &mut self,
        pool: &PgPool,
        l: &Lease,
        strip: Option<&console::Tabs>,
        quiet: Duration,
    ) -> Result<bool, Error> {
        // An unwatched browser sleeps soon. While the run that uses it is still working it
        // stays far longer, so a page Mira is in the middle of survives her thinking.
        let idle = quiet >= UNWATCHED;
        let abandoned = quiet >= UNUSED;
        let mut tx = pool.begin().await?;
        let row = l.authority(&mut tx).await?;
        if let (Some(binding), Some(strip)) = (&self.binding, strip) {
            let items = &strip.items;
            if !self.restored.is_empty() {
                if items.len() == self.restored.len() {
                    self.loading.extend(
                        items
                            .iter()
                            .map(|tab| tab.id)
                            .zip(self.restored.drain(..))
                            .filter_map(|(id, url)| url.map(|s| (id, s))),
                    );
                } else {
                    self.restored.clear()
                }
            }
            self.loading
                .retain(|id, _| items.iter().any(|tab| tab.id == *id));
            let urls: Vec<_> = items
                .iter()
                .map(|tab| {
                    let id = tab.id;
                    let url = if let Some(s) = tab.url.as_deref() {
                        self.loading.remove(&id);
                        Some(s)
                    } else {
                        self.loading.get(&id).map(String::as_str)
                    };
                    url.and_then(|s| address(s, &l.scope))
                })
                .collect();
            let selected = items
                .iter()
                .position(|t| t.id == strip.selected_id)
                .ok_or_else(lost)?;
            let saved = json!({"urls":urls,"selected":selected});
            sqlx::query("INSERT INTO mira_browser_workspaces(conversation_id,host_binding,tabs) SELECT $1,$2,$3 WHERE NOT EXISTS(SELECT FROM mira_browser_workspaces WHERE conversation_id=$1 AND host_binding=$2 AND tabs=$3) ON CONFLICT(conversation_id,host_binding) DO UPDATE SET tabs=excluded.tabs")
                .bind(l.chat).bind(binding).bind(saved).execute(&mut *tx).await?;
        }
        let epoch = row.try_get("epoch")?;
        let sleep=idle && self.epoch==epoch && sqlx::query("UPDATE mira_browser_access g SET state='stopping',policy=NULL,slept=(retained OR $2) WHERE id=$1 AND state='active' AND NOT EXISTS(SELECT FROM mira_browser_commands b JOIN mira_tool_receipts t ON t.id=b.id WHERE b.access_id=g.id AND (b.state IN ('queued','claimed','completed') OR (b.state='consumed' AND t.state='running'))) AND EXISTS(SELECT FROM mira_browser_consoles k WHERE k.access_id=g.id AND k.state='idle') AND ($3 OR NOT EXISTS(SELECT FROM mira_runs r WHERE r.id=g.run_id AND r.owner=g.owner AND r.state='running' AND r.lease_token=g.run_lease AND r.lease_expires_at>clock_timestamp()))")
            .bind(l.access).bind(row.try_get::<String,_>("controller")?=="mira").bind(abandoned).execute(&mut *tx).await?.rows_affected()==1;
        self.epoch = epoch;
        tx.commit().await?;
        Ok(sleep)
    }
}
