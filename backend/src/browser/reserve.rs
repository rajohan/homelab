use super::*;
use url::Url;

pub(super) fn checked_url(input: &str, scope: &str) -> Result<Url, Error> {
    homelab_browser::website(input, scope).ok_or_else(|| {
        Error::bad("Choose an HTTP(S) website within the browser's approved network.")
    })
}

pub(super) async fn check_capacity(
    db: &mut PgConnection,
    owner: &str,
    replacing: Option<Uuid>,
) -> Result<(), Error> {
    let (open, recent): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER(WHERE state<>'closed' AND id IS DISTINCT FROM $2),
                count(*) FILTER(WHERE created_at>clock_timestamp()-interval '1 hour')
         FROM mira_browser_access WHERE owner=$1 AND (state<>'closed' OR created_at>clock_timestamp()-interval '1 hour')"
    )
    .bind(owner).bind(replacing).fetch_one(db).await?;
    if open >= homelab_browser::SESSIONS || recent >= 20 {
        return Err(Error::precondition(
            "Finish another browser session or wait for the browser request limit.",
        ));
    }
    Ok(())
}

pub(super) async fn open(
    pool: &PgPool,
    owner: &str,
    mut operator: Option<Open>,
    run: Option<(Uuid, Uuid)>,
    request: Request,
) -> Result<Value, Error> {
    let entitled = grants::connected(owner);
    let switch = operator.as_mut().and_then(|open| open.switch_to_pc.take());
    let saved = if let Some(offer) = &switch {
        let login = browser_login()?;
        let open = operator
            .as_ref()
            .filter(|open| {
                open.initial_settings.is_none()
                    && open.channel_id.is_none()
                    && open.resume_from.is_none()
            })
            .ok_or_else(|| Error::bad("Choose an existing browser to switch."))?;
        if !entitled || run.is_some() {
            return Err(Error::forbidden(
                "Switching requires your connected browser.",
            ));
        }
        let saved = handoff::prepare(pool, owner, open.conversation_id, offer).await?;
        login.revalidate(false).await?;
        saved
    } else {
        request.profile != Some(Profile::Temporary)
    };
    let initial = request.initial_url.as_deref().unwrap_or("about:blank");
    let public_temporary = run.is_some()
        && !saved
        && (initial == "about:blank"
            || homelab_browser::website(initial, "public-web").is_some());
    let mut tx = pool.begin().await?;
    grants::lock(&mut tx, owner).await?;
    let (conversation_id, resume) = match operator {
        Some(Open {
            conversation_id,
            initial_settings,
            channel_id,
            resume_from,
            switch_to_pc: _,
        }) => {
            if let Some(raw) = initial_settings {
                let settings = match channel_id {
                    Some(channel) => {
                        crate::mira::channel_thread_settings(&mut tx, owner, channel, raw)
                            .await?
                    }
                    None => {
                        crate::mira::validated_chat_settings(&mut tx, owner, raw).await?
                    }
                };
                let inserted=sqlx::query("INSERT INTO mira_conversations(id,owner,title,settings,channel_id) VALUES($1,$2,'New conversation',$3,$4) ON CONFLICT(id) DO NOTHING")
                        .bind(conversation_id).bind(owner).bind(settings).bind(channel_id).execute(&mut *tx).await?.rows_affected();
                if inserted == 1 {
                    crate::event(
                        &mut tx,
                        owner,
                        "conversation.created",
                        &conversation_id.to_string(),
                    )
                    .await?;
                }
            }
            (Some(conversation_id), resume_from)
        }
        None => (None, None),
    };
    let chat=sqlx::query("SELECT c.id,jsonb_build_array(coalesce(u.version,1),b.version,NULL,NULL,NULL) AS controls
            FROM mira_conversations c LEFT JOIN mira_switches u ON u.owner=c.owner AND u.key='autonomy'
            JOIN mira_switches b ON b.owner=c.owner AND b.key='computer:browser' AND b.enabled
            WHERE c.owner=$1 AND c.deleted_at IS NULL AND c.archived_at IS NULL AND coalesce(u.enabled,true)
            AND c.id=coalesce($2::uuid,(SELECT r.conversation_id FROM mira_runs r WHERE r.owner=c.owner AND r.id=$3
                AND r.manual AND r.task_id IS NULL AND r.automation_id IS NULL AND r.state='running' AND NOT r.cancel_requested
                AND r.lease_token=$4 AND r.lease_expires_at>clock_timestamp()
                AND (r.budget_seconds=0 OR r.started_at+r.budget_seconds*interval '1 second'>clock_timestamp()) FOR SHARE OF r)) FOR SHARE OF c")
                .bind(owner).bind(conversation_id).bind(run.map(|r|r.0)).bind(run.map(|r|r.1)).fetch_optional(&mut *tx).await?
                .ok_or_else(||Error::precondition("Enable browser access and open an active chat."))?;
    let cid: Uuid = chat.try_get("id")?;
    if let Some(offer) = &switch {
        let unchanged: Option<bool> = sqlx::query_scalar(
            "SELECT id=$3 AND state='closed' AND controls=$4 FROM mira_browser_access
             WHERE owner=$1 AND conversation_id=$2 ORDER BY created_at DESC,id DESC LIMIT 1"
        ).bind(owner).bind(cid).bind(offer.id).bind(chat.try_get::<Value,_>("controls")?).fetch_optional(&mut *tx).await?;
        if unchanged != Some(true) {
            return Err(Error::conflict("The browser changed during the switch."));
        }
    }
    if let Some(previous) = resume {
        let former = grants::get(&mut tx, owner, previous)
            .await?
            .filter(|r| r.get::<Uuid, _>("conversation_id") == cid)
            .ok_or_else(|| {
                Error::missing("This chat's former browser is unavailable.")
            })?;
        if former.try_get::<&str, _>("state")? != "closed"
            || !former.try_get::<bool, _>("slept")?
        {
            let out = grants::summary(&former, ())?;
            tx.commit().await?;
            return Ok(json!(out));
        }
        let latest:Uuid=sqlx::query_scalar("SELECT id FROM mira_browser_access WHERE owner=$1 AND conversation_id=$2 ORDER BY created_at DESC,id DESC LIMIT 1")
            .bind(owner).bind(cid).fetch_one(&mut *tx).await?;
        if latest != previous {
            let row = grants::get(&mut tx, owner, latest)
                .await?
                .ok_or_else(|| Error::conflict("Browser changed."))?;
            let out = grants::summary(&row, ())?;
            tx.commit().await?;
            return Ok(json!(out));
        }
    }
    let live:Option<Uuid>=sqlx::query_scalar("SELECT id FROM mira_browser_access WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','active')")
        .bind(owner).bind(cid).fetch_optional(&mut *tx).await?;
    if let Some((rid, _)) = run {
        let previous:Option<(Uuid,bool)>=sqlx::query_as("SELECT id,slept FROM mira_browser_access WHERE owner=$1 AND run_id=$2 ORDER BY created_at DESC,id DESC LIMIT 1")
             .bind(owner).bind(rid).fetch_optional(&mut *tx).await?;
        if previous.is_some_and(|(id, slept)| !slept && Some(id) != live) {
            return Err(Error::forbidden(
                "The operator stopped this run's browser. Start a new message to browse again.",
            ));
        }
    }
    let id = if let Some(id) = live {
        if switch.is_some() {
            return Err(Error::conflict("A different browser has already opened."));
        }
        let a = grants::get(&mut tx, owner, id)
            .await?
            .ok_or_else(|| Error::conflict("The browser is closing."))?;
        if !a.try_get::<bool, _>("available")? {
            return Err(Error::conflict(
                "The browser is closing. Try again shortly.",
            ));
        }
        let policy = a
            .try_get::<Option<Value>, _>("policy")?
            .ok_or_else(|| Error::conflict("The browser is closing."))?;
        let scope = policy["origins"][0]
            .as_str()
            .ok_or_else(|| Error::conflict("The browser network changed."))?;
        if policy["connected"] == true && !entitled {
            return Err(Error::conflict("The browser network changed."));
        }
        if initial != "about:blank" {
            checked_url(initial, scope)?;
        }
        // A session that asked for the saved profile while another one held it runs on
        // temporary storage, and is still the saved choice when it is asked for again.
        // A browser the operator opened is used as they opened it, whichever profile a
        // run asks for, also when the run that took it over asks again.
        let operators = match run {
            Some(_) if a.try_get::<bool, _>("retained")? => true,
            Some((rid, _)) if a.try_get::<Option<Uuid>, _>("run_id")? == Some(rid) => {
                a.try_get::<bool, _>("operator_session")?
            }
            _ => false,
        };
        if request.profile.is_some()
            && !operators
            && (a.try_get::<Option<Uuid>, _>("profile_id")?.is_some()
                || policy["savedRequested"] == true)
                != saved
        {
            return Err(Error::conflict(
                "This chat already has a browser using another profile.",
            ));
        }
        if let Some((rid, lease)) = run {
            let retained = a.try_get::<bool, _>("retained")?;
            let same = !retained
                && a.try_get::<Option<Uuid>, _>("run_id")? == Some(rid)
                && a.try_get::<Option<Uuid>, _>("run_lease")? == Some(lease);
            if !same {
                if !retained {
                    return Err(Error::conflict(
                        "This chat already has a browser using another profile or run.",
                    ));
                }
                let idle:bool=sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended('mira:browser:input:'||$1::uuid::text,0))
                  AND EXISTS(SELECT 1 FROM mira_browser_consoles WHERE access_id=$1 AND controller='human' AND state='idle' FOR UPDATE)").bind(id).fetch_one(&mut *tx).await?;
                if !idle {
                    return Err(Error::conflict(
                        "The operator is using a browser control.",
                    ));
                }
                // The session records that it is the operator's, so it goes back to them
                // when this run ends.
                sqlx::query("UPDATE mira_browser_access SET run_id=$1,run_lease=$2,retained=false,policy=policy||'{\"operators\":true}',download_origin=NULL,download_approval=NULL WHERE id=$3").bind(rid).bind(lease).bind(id).execute(&mut *tx).await?;
                sqlx::query("UPDATE mira_browser_consoles SET controller='mira',epoch=$1,attempts='[]',frame=NULL,frame_at=NULL,file_frame=NULL,file_frame_at=NULL WHERE access_id=$2").bind(Uuid::now_v7()).bind(id).execute(&mut *tx).await?;
                crate::event(&mut tx, owner, "browser.resumed_for_chat", &id.to_string())
                    .await?;
            }
        }
        id
    } else {
        check_capacity(&mut tx, owner, None).await?;
        // The operator's own chats reach the home network and the internet alike. A new
        // temporary public task runs in the isolated server guest, without the home network.
        let connected = entitled && !public_temporary;
        let scope = if connected {
            "connected-web"
        } else {
            "public-web"
        };
        let origins = json!([scope]);
        let initial = if initial == "about:blank" {
            initial.to_owned()
        } else {
            checked_url(initial, scope)?.to_string()
        };
        let mut policy = json!({"origins":origins,"initialUrl":initial,"mode":"control","delegated":true});
        if connected {
            policy["connected"] = json!(true);
            policy["networkVersion"] = json!(2);
        }
        if let Some(offer) = switch {
            policy["switchToPc"] = json!(offer);
        }
        // The saved profile holds one browser at a time. A further session of the account
        // starts with temporary storage instead of waiting for it.
        let profile = if saved {
            let id = profiles::reserve(&mut tx, owner, &origins, connected).await?;
            if id.is_none() {
                policy["savedRequested"] = json!(true);
            }
            id
        } else {
            None
        };
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO mira_browser_access(id,owner,conversation_id,run_id,run_lease,controls,mode,policy,profile_id,retained) VALUES($1,$2,$3,$4,$5,$6,'control',$7,$8,$9)")
            .bind(id).bind(owner).bind(cid).bind(run.map(|r|r.0)).bind(run.map(|r|r.1)).bind(chat.try_get::<Value,_>("controls")?).bind(policy).bind(profile).bind(run.is_none()).execute(&mut *tx).await?;
        sqlx::query("INSERT INTO mira_browser_consoles(access_id,controller,epoch) VALUES($1,$2,$3)").bind(id).bind(if run.is_some(){"mira"}else{"human"}).bind(Uuid::now_v7()).execute(&mut *tx).await?;
        crate::event(&mut tx, owner, "browser.access_requested", &id.to_string()).await?;
        id
    };
    let row = grants::get(&mut tx, owner, id)
        .await?
        .ok_or_else(|| Error::conflict("Browser changed."))?;
    let out = grants::summary(&row, ())?;
    tx.commit().await?;
    Ok(json!(out))
}
