use super::{commands::Command, live::QueryParams, *};
use crate::web::Browser;
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, OnceLock, Weak},
    time::{Duration, Instant},
};
use tokio::sync::{Mutex, watch};

const LEASE: Duration = Duration::from_secs(120);

/// The private companion listener and the dashboard share these short-lived, per-window bindings.
/// The PC receives opaque challenge IDs; the dashboard session stays in the web process.
#[derive(Clone, Default)]
struct Slot {
    window: Arc<Mutex<Option<Window>>>,
    // Resolving, expiring or replacing the window drops the owning pending challenge.
    child: Arc<std::sync::Mutex<Weak<Uuid>>>,
}
static WINDOWS: LazyLock<std::sync::Mutex<HashMap<Uuid, Slot>>> =
    LazyLock::new(Default::default);
static SWEEP: OnceLock<()> = OnceLock::new();

fn slot(id: Uuid, create: bool) -> Option<Slot> {
    SWEEP.get_or_init(|| {
        tokio::spawn(async {
            loop {
                tokio::time::sleep(LEASE).await;
                WINDOWS.lock().expect("windows registry").retain(|_, v| {
                    Arc::strong_count(&v.window) > 1
                        || v.window
                            .try_lock()
                            .map_or(true, |w| w.as_ref().is_some_and(Window::alive))
                });
            }
        });
    });
    let mut entries = WINDOWS.lock().expect("windows registry");
    if create {
        Some(entries.entry(id).or_default().clone())
    } else {
        entries.get(&id).cloned()
    }
}

#[derive(Clone)]
pub(super) struct Binding {
    id: Uuid,
    epoch: Uuid,
    process: Uuid,
    pc: Uuid,
    host: Uuid,
    opener: Browser,
}

fn ended() -> Error {
    Error::precondition("This browser verification has ended.")
}

impl Binding {
    pub(super) async fn guard(&self, db: &mut PgConnection) -> Result<(), Error> {
        let available: Option<Uuid>=sqlx::query_scalar("SELECT p.id FROM mira_browser_processes p JOIN mira_computers c ON c.connection_id=p.desktop_connection_id
            JOIN mira_browser_consoles k ON k.access_id=p.access_id
            WHERE c.owner=$1 AND p.id=$2 AND p.access_id=$3 AND p.desktop_connection_id=$4 AND p.host_id=$5
            AND p.state='active' AND p.phase='created' AND p.lease_expires_at>clock_timestamp()
            AND k.epoch=$6 AND c.state='paired' AND c.expires_at>clock_timestamp() AND c.connection_expires_at>clock_timestamp()
            FOR SHARE OF p,c,k").bind(&self.opener.owner).bind(self.process).bind(self.id).bind(self.pc).bind(self.host).bind(self.epoch).fetch_optional(db).await?;
        if available.is_none() || self.opener.expired() {
            return Err(ended());
        }
        Ok(())
    }

    async fn live(&self, pool: &PgPool) -> Result<(), Error> {
        self.opener.revalidate(false).await?;
        let r = live::route(
            pool,
            &self.opener.owner,
            &QueryParams::new(self.id, Some(self.epoch)),
        )
        .await?;
        if !r.input
            || r.process != self.process
            || r.host != self.host
            || r.desktop != Some(self.pc)
        {
            return Err(ended());
        }
        self.guard(&mut *pool.acquire().await?).await
    }
}

#[derive(Clone)]
enum Action {
    Tabs(Command),
    Foreground(Value),
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Navigation {
    Foreground,
    Open,
    Navigate,
    Close,
    Select,
    Back,
    Forward,
    Reload,
    Clear,
    Devtools,
    Viewport,
}
#[derive(serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Verification {
    action: Navigation,
    destination: Option<String>,
    fresh: bool,
}

impl Action {
    fn description(&self) -> (Navigation, Option<String>) {
        match self {
            Self::Foreground(_) => (Navigation::Foreground, None),
            Self::Tabs(c) => c.navigation().expect("tab command"),
        }
    }
    async fn apply(
        self,
        pool: &PgPool,
        b: &Binding,
        until: Instant,
    ) -> Result<Value, Error> {
        if Instant::now() >= until || b.opener.expired() {
            return Err(ended());
        }
        match self {
            Self::Tabs(c) => {
                commands::enqueue(pool, &b.opener.owner, c, Some((b, until))).await
            }
            Self::Foreground(req) => {
                let v=host_http::json_request(b.host,"/viewer",json!({"owner":b.opener.owner,"accessId":b.id,"epoch":b.epoch,"request":req}),64*1024,viewer::RESPONSE_TIMEOUT).await?;
                if v["ok"] != true || v.get("focused").is_some_and(|f| !f.is_boolean()) {
                    return Err(ended());
                }
                b.live(pool).await?;
                let mut out = json!({"ok":true});
                if let Some(f) = v.get("focused") {
                    out["focused"] = f.clone();
                }
                Ok(out)
            }
        }
    }
}

struct Pending {
    parent: Uuid,
    child: Arc<Uuid>,
    child_login: Option<Browser>,
    deadline: Instant,
    action: Action,
    done: watch::Sender<()>,
}

struct Window {
    binding: Binding,
    advertised: Arc<std::sync::Mutex<Weak<Uuid>>>,
    attached: bool,
    lease: Instant,
    receipt: Option<(Instant, Browser)>,
    pending: Option<Pending>,
}

/// The sign-ins that proved themselves anew for input beside Mira, by session and by
/// period of control.
static BESIDE: LazyLock<std::sync::Mutex<Vec<(Uuid, Uuid, String)>>> =
    LazyLock::new(Default::default);

/// Lets a sign-in use the Windows browser while Mira controls it once it has been
/// verified recently. One proof holds for the period of control it was given in.
pub(super) async fn beside(
    who: &Browser,
    access: Uuid,
    epoch: Uuid,
) -> Result<(), Error> {
    let key = (access, epoch, who.login_id());
    let known = |key: &(Uuid, Uuid, String)| {
        BESIDE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(key)
    };
    if known(&key) {
        return Ok(());
    }
    who.revalidate(true).await?;
    let mut proven = BESIDE.lock().unwrap_or_else(|e| e.into_inner());
    if proven.len() >= 64 {
        proven.remove(0);
    }
    proven.push(key);
    Ok(())
}

async fn fresh(who: &Browser) -> Result<bool, Error> {
    match who.revalidate(true).await {
        Ok(()) => Ok(true),
        Err(e)
            if e.0 == axum::http::StatusCode::PRECONDITION_FAILED
                && e.1 == "STEP_UP_REQUIRED" =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

impl Window {
    fn alive(&self) -> bool {
        self.lease > Instant::now() && !self.binding.opener.expired()
    }
    fn pending(&mut self) -> Option<&mut Pending> {
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.deadline <= Instant::now())
        {
            self.pending = None;
        }
        self.pending.as_mut()
    }
    async fn operate(
        &mut self,
        pool: &PgPool,
        action: Action,
        device: bool,
    ) -> Result<Value, Error> {
        self.binding.live(pool).await?;
        if !self.alive() {
            return Err(ended());
        }
        if let Some(p) = self.pending() {
            return Ok(prompt(p, device));
        }
        let mut verified = fresh(&self.binding.opener).await?;
        if !verified
            && self.attached
            && let Some((until, proof)) = &self.receipt
            && *until > Instant::now()
        {
            verified = fresh(proof).await.unwrap_or(false);
        }
        if verified {
            let attach = matches!(action, Action::Foreground(_));
            let result = action.apply(pool, &self.binding, self.lease).await?;
            self.attached |= attach;
            return Ok(result);
        }
        let p = Pending {
            parent: Uuid::new_v4(),
            child: Arc::new(Uuid::new_v4()),
            deadline: Instant::now() + LEASE,
            child_login: None,
            action,
            done: watch::channel(()).0,
        };
        let result = prompt(&p, device);
        if self.attached {
            *self.advertised.lock().expect("window prompt") = Arc::downgrade(&p.child);
        }
        self.pending = Some(p);
        Ok(result)
    }
}
fn prompt(p: &Pending, device: bool) -> Value {
    json!(output::CommandStatus::Verify {
        challenge_id: if device { *p.child } else { p.parent }
    })
}

pub(super) async fn foreground(
    pool: &PgPool,
    who: Browser,
    id: Uuid,
    epoch: Uuid,
    r: &live::Route,
    req: Value,
) -> Result<Value, Error> {
    let pc = r.desktop.filter(|_| r.input).ok_or_else(ended)?;
    let slot = slot(id, true).expect("requested slot");
    let mut entry = slot.window.lock().await;
    let same = entry.as_ref().is_some_and(|w| {
        w.alive()
            && w.binding.opener.same_login(&who)
            && w.binding.epoch == epoch
            && w.binding.process == r.process
            && w.binding.host == r.host
            && w.binding.pc == pc
    });
    if !same {
        // Replacing another dashboard login's active verification pair is a
        // handover. Presenting the operator's existing page creates no MFA receipt.
        let replace_login = entry.as_ref().is_some_and(|w| {
            w.alive() && w.attached && !w.binding.opener.same_login(&who)
        });
        who.revalidate(replace_login).await?;
        *entry = Some(Window {
            binding: Binding {
                id,
                epoch,
                process: r.process,
                pc,
                host: r.host,
                opener: who,
            },
            advertised: slot.child.clone(),
            lease: Instant::now() + LEASE,
            attached: false,
            pending: None,
            receipt: None,
        });
    }
    let window = entry.as_mut().ok_or_else(ended)?;
    window.binding.live(pool).await?;
    let result = Action::Foreground(req)
        .apply(pool, &window.binding, window.lease)
        .await?;
    window.attached = true;
    Ok(result)
}
pub(super) async fn dashboard(
    pool: &PgPool,
    who: Browser,
    c: Command,
) -> Result<Value, Error> {
    if c.navigation().is_some()
        && let Some(slot) = slot(c.id, false)
    {
        let mut entry = slot.window.lock().await;
        if let Some(w) = entry.as_mut().filter(|w| {
            w.attached
                && w.alive()
                && w.binding.epoch == c.epoch
                && w.binding.opener.same_login(&who)
        }) {
            return w.operate(pool, Action::Tabs(c), false).await;
        }
    }
    who.revalidate(true).await?;
    commands::enqueue(pool, &who.owner, c, None).await
}

pub(super) async fn pending(
    who: &Browser,
    id: Uuid,
    epoch: Option<Uuid>,
) -> Option<Uuid> {
    let slot = slot(id, false)?;
    let mut guard = slot.window.lock().await;
    let w = guard.as_mut().filter(|w| {
        w.alive()
            && w.binding.opener.same_login(who)
            && epoch.is_none_or(|e| e == w.binding.epoch)
    })?;
    w.pending().map(|p| p.parent)
}
pub(super) async fn release(owner: &str, id: Uuid, epoch: Option<Uuid>) {
    if let Some(slot) = slot(id, false) {
        let mut entry = slot.window.lock().await;
        if entry.as_ref().is_some_and(|w| {
            w.binding.opener.owner == owner && epoch.is_none_or(|e| w.binding.epoch == e)
        }) {
            *entry = None;
        }
    }
}

pub(crate) fn device_prompt(owner: &str, id: Uuid, connection: Uuid) -> Option<Value> {
    if let Some(slot) = slot(id, false) {
        // Foreground can hold the window lock until this poll delivers its work.
        // Keep a live prompt on contention, but clear a resolved one before the PC
        // executes the approved action, including when it was confirmed in chat.
        let Ok(mut entry) = slot.window.try_lock() else {
            return (slot.child.lock().expect("window prompt").strong_count() == 0)
                .then_some(Value::Null);
        };
        if let Some(w) = entry.as_mut().filter(|w| {
            w.alive() && w.binding.opener.owner == owner && w.binding.pc == connection
        }) {
            w.lease = Instant::now() + LEASE;
            let epoch = w.binding.epoch;
            if w.attached
                && let Some(p) = w.pending()
            {
                return Some(json!({"epoch":epoch,"id":*p.child}));
            }
        }
    }
    Some(Value::Null)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DeviceCommand {
    epoch: Uuid,
    command_id: Uuid,
    command: Value,
    connection_id: Uuid,
    access_id: Uuid,
}

pub(crate) fn device_connection(input: &Value) -> Result<Uuid, Error> {
    Ok(serde_json::from_value::<DeviceCommand>(input.clone())?.connection_id)
}
pub(crate) async fn device(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let req: DeviceCommand = serde_json::from_value(input)?;
    let c: Command = serde_json::from_value(
        json!({"id":req.access_id,"epoch":req.epoch,"commandId":req.command_id,"operation":{"method":"tabs","input":req.command}}),
    )?;
    if matches!(
        c.navigation(),
        Some((Navigation::Devtools | Navigation::Viewport, _))
    ) {
        return Err(Error::bad("Unsupported detached window command."));
    }
    if let Some(slot) = slot(req.access_id, false) {
        let mut entry = slot.window.lock().await;
        if let Some(w) = entry.as_mut().filter(|w| {
            w.attached
                && w.alive()
                && w.binding.epoch == req.epoch
                && w.binding.pc == req.connection_id
                && w.binding.opener.owner == owner
        }) {
            return w.operate(pool, Action::Tabs(c), true).await;
        }
    }
    Ok(json!({"status":"unavailable"}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Inspect {
    id: Uuid,
    #[serde(default)]
    wait: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Resolve {
    id: Uuid,
    approve: bool,
}

fn belongs(w: &mut Window, id: Uuid, who: &Browser) -> bool {
    if !w.alive() || w.binding.opener.owner != who.owner {
        return false;
    }
    let attached = w.attached;
    let original = w.binding.opener.same_login(who);
    let Some(p) = w.pending() else {
        return false;
    };
    if p.parent == id {
        return original;
    }
    if attached && *p.child == id {
        return p
            .child_login
            .get_or_insert_with(|| who.clone())
            .same_login(who);
    }
    false
}
async fn find(
    id: Uuid,
    who: &Browser,
) -> Option<tokio::sync::OwnedMutexGuard<Option<Window>>> {
    let slots = WINDOWS
        .lock()
        .expect("windows registry")
        .values()
        .cloned()
        .collect::<Vec<_>>();
    for slot in slots {
        let mut guard = slot.window.lock_owned().await;
        if guard.as_mut().is_some_and(|w| belongs(w, id, who)) {
            return Some(guard);
        }
    }
    None
}
pub(super) async fn inspect(
    pool: &PgPool,
    who: Browser,
    req: Inspect,
) -> Result<Value, Error> {
    if req.wait
        && let Some(mut guard) = find(req.id, &who).await
    {
        let mut done = guard
            .as_mut()
            .and_then(|w| w.pending())
            .ok_or_else(ended)?
            .done
            .subscribe();
        drop(guard);
        let _ = tokio::time::timeout(Duration::from_secs(7), done.changed()).await;
    }
    let Some(mut guard) = find(req.id, &who).await else {
        return Ok(Value::Null);
    };
    let w = guard.as_mut().ok_or_else(ended)?;
    if w.binding.live(pool).await.is_err() {
        w.pending = None;
        return Ok(Value::Null);
    }
    let fresh = fresh(&who).await?;
    let Some(p) = w.pending() else {
        return Ok(Value::Null);
    };
    let (action, destination) = p.action.description();
    Ok(json!(Verification {
        action,
        destination,
        fresh
    }))
}
pub(super) async fn resolve(
    pool: &PgPool,
    who: Browser,
    req: Resolve,
) -> Result<Value, Error> {
    let Some(mut guard) = find(req.id, &who).await else {
        return Ok(json!(false));
    };
    let w = guard.as_mut().ok_or_else(ended)?;
    who.revalidate(req.approve).await?;
    if w.binding.live(pool).await.is_err() {
        w.pending = None;
        return Ok(json!(false));
    }
    if !w.alive() || w.pending().is_none() {
        return Ok(json!(false));
    }
    let p = w.pending.take().ok_or_else(ended)?;
    drop(p.child);
    if req.approve {
        let attach = matches!(p.action, Action::Foreground(_));
        p.action
            .apply(pool, &w.binding, w.lease.min(p.deadline))
            .await?;
        w.attached |= attach;
        w.receipt = Some((Instant::now() + Duration::from_secs(300), who));
    }
    Ok(json!(true))
}
