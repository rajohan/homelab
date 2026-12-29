use super::{
    Cleanup,
    channel::Channel,
    commands, configuration,
    display::{Displays, Listener},
    lease::{self, Lease},
    lost,
    tabs::Tabs,
    unavailable,
};
use crate::Error;
use homelab_workspace::engine::{ContainerKind, Creation, Engine, Host};
use serde_json::json;
use sqlx::PgPool;
use std::sync::Arc;
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{self, Duration, Instant},
};

/// Rechecking can itself block. The monotonic grant deadline also fences a stalled database.
async fn monitor(
    pool: &PgPool,
    l: &Lease,
    mut stop: watch::Receiver<bool>,
    mut until: Instant,
) -> Result<(), Error> {
    loop {
        tokio::select! {
            biased;
            _=stop.wait_for(|s|*s)=>return Ok(()),
            _=time::sleep_until(until)=>return Err(lost()),
            _=time::sleep(Duration::from_millis(750))=>{}
        }
        let started = Instant::now();
        let permit = time::timeout_at(until, l.renew(pool))
            .await
            .map_err(|_| lost())??;
        until = started + permit;
    }
}

async fn session(
    pool: PgPool,
    host: Arc<Host>,
    engine: Engine,
    chosen: (Lease, Option<super::desktop::Link>),
    displays: Displays,
    downloads: super::device::Downloads,
    stop: watch::Receiver<bool>,
) -> Result<(), Error> {
    let (l, desktop) = chosen;
    let (mut channel, mut rejected) = (None, false);
    let result = {
        let work = async {
            let pc = desktop.as_ref().map(|l| l.device_id());
            let (mut tabs, mut grant) = Tabs::load(&pool, &l, pc).await?;
            let slot = l.slot.and_then(|i| host.networks.as_ref()?.get(i));
            let mut container = None;
            if let Some(link) = desktop {
                grant["ownerId"] = json!(l.owner);
                if let Some(profile) = l.profile {
                    grant["savedProfileId"] = json!(profile);
                }
                channel = Some(Channel::windows(link, &pool, &l));
            } else {
                let snapshot = l.snapshot(&pool).await?;
                let owned =
                    engine.container(ContainerKind::Browser, l.id, &host.image_id);
                l.phase(&pool, "reserved", "creating", None).await?;
                let id = match engine
                    .create_browser(l.id, &host.image_id, slot, l.profile.is_some())
                    .await
                    .map_err(unavailable)?
                {
                    Creation::Created(id) => id,
                    Creation::Rejected => {
                        rejected = true;
                        return Err(Error::precondition(
                            "Docker rejected the browser container.",
                        ));
                    }
                };
                l.phase(&pool, "creating", "created", Some(&id)).await?;
                channel = Some(Channel::local(
                    owned.attach(&id).await.map_err(unavailable)?,
                ));
                l.renew(&pool).await?;
                owned.start(&id).await.map_err(unavailable)?;
                l.renew(&pool).await?;
                if let Some(s) = slot {
                    engine
                        .verify_slot(&s.egress(), Some(&id), s.mode())
                        .await
                        .map_err(unavailable)?;
                }
                if l.profile.is_some()
                    && let Some(Channel::Local(server)) = &mut channel
                {
                    server
                        .restore(snapshot.as_deref())
                        .await
                        .map_err(unavailable)?;
                }
                container = Some(id);
            }
            let io = channel.as_mut().ok_or_else(lost)?;
            io.initialize(grant).await?;
            if pc.is_some() {
                l.phase(&pool, "reserved", "created", None).await?;
            }
            let (endpoint, mut clipboard) = super::stream::Endpoint::new(
                engine.clone(),
                l.id,
                &host.image_id,
                container.as_deref(),
            );
            let mut retired = endpoint.closed();
            let (requests, mut viewer) = super::viewer::Queue::new();
            let view = displays.register(&l, endpoint.clone(), pc.map(|_| requests));
            let mut gestures = super::gestures::Gestures::default();
            let mut files = super::files::Transfers::default();
            let mut last_activity = Instant::now();
            let mut checkpoint = time::interval(Duration::from_secs(2));
            checkpoint.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
            let mut poll = time::interval(Duration::from_millis(160));
            poll.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
            // The tab list of someone watching follows the page sooner than the checkpoint.
            let mut strips = time::interval(Duration::from_millis(500));
            strips.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _=async { let _=retired.wait_for(|r|*r).await; }=>return Err(lost()),
                    _=checkpoint.tick()=>{
                        if let Some(s)=slot{engine.verify_slot(&s.egress(),container.as_deref(),s.mode()).await.map_err(unavailable)?;}
                        let strip=io.workspace().await?
                            .map(|strip|crate::browser::console::validated_tabs(strip,&l.scope).ok_or_else(lost)).transpose()?;
                        if view.requested(){last_activity=Instant::now();}
                        if tabs.checkpoint(&pool,&l,strip.as_ref(),last_activity.elapsed()).await?{return Ok(())}
                        if let Some(strip)=strip{view.publish(strip,tabs.epoch);}
                    }
                    Some(request)=viewer.recv(),if pc.is_some()=>{
                        request.run(&pool,&l,pc.ok_or_else(lost)?,io).await;
                        last_activity=Instant::now();
                    }
                    Some(request)=clipboard.recv()=>{
                        request.run(&pool,&l,io,&endpoint.control).await?;
                        last_activity=Instant::now();
                    }
                    _=poll.tick()=>{
                        if !io.synchronize().await? {continue;}
                        gestures.sync(&pool,&l,io,&endpoint.control,&view,&mut files).await?;
                        if commands::step(&pool,&l,io,&mut tabs,&mut files,&downloads,&endpoint).await? {
                            last_activity=Instant::now();
                            // What a command did to the tabs shows at once.
                            strips.reset_immediately();
                        }
                    }
                    _=strips.tick(),if view.requested()=>{
                        if let Some(strip)=io.workspace().await? {
                            view.publish(crate::browser::console::validated_tabs(strip,&l.scope).ok_or_else(lost)?,tabs.epoch);
                        }
                    }
                }
            }
        };
        let start = Instant::now();
        match l.renew(&pool).await {
            Ok(permit) => {
                tokio::select! {biased; r=monitor(&pool,&l,stop,start+permit)=>r, r=work=>r}
            }
            Err(e) => Err(e),
        }
    };
    let cleanup = l.cleaning(&pool, rejected).await?;
    if let Some(io) = channel
        && let Ok(Some(snapshot)) = io.close(l.profile.is_some()).await
    {
        // A storage failure must not strand a live process.
        if l.save(&pool, snapshot).await.is_err() {
            tracing::error!("Browser profile checkpoint was not saved");
        }
    }
    cleanup.reconcile(&pool, &engine).await?;
    l.outcome(&pool, result).await
}
pub(crate) async fn serve(
    pool: &PgPool,
    once: bool,
    shutdown: impl Future<Output = ()>,
    pulse: Option<&super::super::host::Pulse>,
) -> Result<(), Error> {
    let host = Arc::new(configuration()?);
    let engine = Engine::local(&host.socket_path).map_err(unavailable)?;
    let mut lock = pool.acquire().await?.detach();
    let exclusive:bool=sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended('homelab:mira:browser-host:'||$1,0))")
        .bind(host.host_id.to_string()).fetch_one(&mut lock).await?;
    if !exclusive {
        return Err(Error::conflict("This browser host is already running."));
    }
    let (stop, stopped) = watch::channel(false);
    let displays = Displays::default();
    let devices = super::desktop::Devices::default();
    let downloads = super::device::Downloads::default();
    let listener = Listener::bind(host.host_id).await?;
    let mut jobs = JoinSet::new();
    let run = async {
        let mut tick = time::interval(Duration::from_millis(500));
        tick.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
        loop {
            tick.tick().await;
            devices.expire();
            sqlx::query("SELECT 1").execute(&mut lock).await?;
            if let Some(c) = Cleanup::claim(pool, host.host_id).await? {
                // An uncertain creation retains its slot. Other independent sessions still proceed.
                if let Err(e) = c.reconcile(pool, &engine).await {
                    tracing::warn!(error = %e.1, "Browser recovery failed");
                }
            }
            while let Some(job) = jobs.try_join_next() {
                match job {
                    Ok(Ok(())) => {}
                    Ok(Err(Error(_, s))) => {
                        tracing::warn!(error = %s, "Browser session closed")
                    }
                    Err(_) => return Err(lost()),
                }
            }
            for (access, owner) in lease::pending(pool).await? {
                if let Some(l) =
                    Lease::reserve(pool, &host, access, owner, &devices).await?
                {
                    jobs.spawn(session(
                        pool.clone(),
                        host.clone(),
                        engine.clone(),
                        l,
                        displays.clone(),
                        downloads.clone(),
                        stopped.clone(),
                    ));
                }
            }
            if let Some(pulse) = pulse {
                pulse.send_replace(Some(std::time::Instant::now()));
            }
            if once {
                while let Some(job) = jobs.join_next().await {
                    job.map_err(|_| lost())??
                }
                return Ok(());
            }
        }
    };
    let result = tokio::select! {res=run=>res,res=listener.serve(pool,host.host_id,&displays,&devices)=>res,res=super::device::serve(pool,host.host_id,downloads.clone(),devices.clone(),displays.clone())=>res,_=shutdown=>Ok(())};
    stop.send_replace(true);
    while jobs.join_next().await.is_some() {}
    result
}
