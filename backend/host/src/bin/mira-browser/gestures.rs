//! Bind a trusted user file gesture to the current control epoch, document and Chromium node.
use super::{
    page::{Document, Handle, Observation, bounded, document},
    tabs::{Tab, Tabs, invalid},
};
use chrono::{SecondsFormat, Utc};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io,
    time::{Duration, Instant},
};
use uuid::Uuid;

pub(super) struct Binding {
    pub(super) id: Uuid,
    pub(super) epoch: Uuid,
    pub(super) field: &'static str,
}
pub(super) struct Events {
    session: String,
    frame: String,
    chooser: Option<(u64, i64)>,
    download: Option<(String, String, i64)>,
}
impl Events {
    pub(super) fn record(&mut self, event: &Value) {
        let p = &event["params"];
        if event["sessionId"] != self.session || p["frameId"] != self.frame {
            return;
        }
        let now = Utc::now().timestamp_millis();
        match event["method"].as_str() {
            Some("Page.fileChooserOpened") => {
                self.chooser = p["backendNodeId"].as_u64().map(|node| (node, now))
            }
            Some("Page.downloadWillBegin") => {
                if let Some(url) = p["url"].as_str().filter(|u| u.len() <= 8192) {
                    self.download = Some((
                        url.to_owned(),
                        bounded(p["suggestedFilename"].as_str().unwrap_or(""), 200)
                            .to_owned(),
                        now,
                    ));
                }
            }
            _ => (),
        }
    }
}
struct Armed {
    tab: Tab,
    document: Document,
    epoch: Uuid,
    context: i64,
}
#[derive(Default)]
pub(super) struct Gestures {
    armed: Option<Armed>,
    published: Option<Uuid>,
}
impl Gestures {
    fn disarm(&mut self, tabs: &mut Tabs) {
        tabs.browser.events = None;
        if let Some(old) = self.armed.take() {
            let _=old.tab.call(&mut tabs.browser,"Runtime.callFunctionOn",json!({"executionContextId":old.context,"functionDeclaration":homelab_browser::renderer::FILE_GESTURE,"arguments":[{"value":null}],"returnByValue":true}));
        }
    }
    pub(super) fn sample(
        &mut self,
        tabs: &mut Tabs,
        epoch: Option<Uuid>,
        seen: &mut Option<Observation>,
    ) -> io::Result<Value> {
        if !tabs.control || (!tabs.uploads && !tabs.downloads) {
            return Ok(Value::Null);
        }
        let tab = tabs.selected_tab()?;
        if tabs
            .browser
            .hub()
            .dialog()
            .is_some_and(|d| d.session == tab.session)
        {
            // A page that waits in a dialog offers no file control.
            return Ok(Value::Null);
        }
        let doc = document(tabs, &tab.session)?;
        let mut cleared = Value::Null;
        if let Some(old) = self.published
            && !seen.as_ref().is_some_and(|o| {
                o.tab == tab.id
                    && o.document == doc
                    && Instant::now() < o.until
                    && o.gesture
                        .as_ref()
                        .is_some_and(|g| g.id == old && Some(g.epoch) == epoch)
            })
        {
            if seen
                .as_ref()
                .and_then(|o| o.gesture.as_ref())
                .is_some_and(|g| g.id == old)
            {
                *seen = None;
            }
            self.published = None;
            cleared = json!({"cleared":old});
        }
        if self.armed.as_ref().is_some_and(|a| {
            Some(a.epoch) != epoch
                || a.tab.id != tab.id
                || Some(&a.document) != doc.as_ref()
        }) {
            self.disarm(tabs);
        }
        let (Some(doc), Some(epoch)) = (doc, epoch) else {
            return Ok(cleared);
        };
        if self.armed.is_none() {
            let world = tab.call(
                &mut tabs.browser,
                "Page.createIsolatedWorld",
                json!({"frameId":doc.id,"worldName":"mira-operator-file-controls"}),
            )?;
            tab.call(&mut tabs.browser, "Page.enable", json!({}))?;
            tabs.browser.events = Some(Events {
                session: tab.session.clone(),
                frame: doc.id.clone(),
                chooser: None,
                download: None,
            });
            self.armed = Some(Armed {
                tab: tab.clone(),
                document: doc.clone(),
                epoch,
                context: world["executionContextId"].as_i64().ok_or_else(invalid)?,
            });
        }
        let context = self.armed.as_ref().ok_or_else(invalid)?.context;
        let now = Utc::now().timestamp_millis();
        let events = tabs.browser.events.as_mut().ok_or_else(invalid)?;
        let chooser = events
            .chooser
            .take()
            .filter(|(_, at)| (0..1800).contains(&(now - at)));
        let response = events
            .download
            .clone()
            .filter(|(_, _, at)| (0..6000).contains(&(now - at)));
        let group = "mira-clicked-file";
        let inspect = (|| -> io::Result<Option<(Value, u64)>> {
            let chosen = if let Some((node, _)) = chooser {
                tab.call(&mut tabs.browser,"DOM.resolveNode",json!({"backendNodeId":node,"objectGroup":group,"executionContextId":context})).ok()
                    .and_then(|r|r["object"]["objectId"].as_str().map(|id|json!({"objectId":id})))
            } else {
                None
            };
            let result=tab.call(&mut tabs.browser,"Runtime.callFunctionOn",json!({"executionContextId":context,"objectGroup":group,"functionDeclaration":homelab_browser::renderer::FILE_GESTURE,"arguments":[
                {"value":epoch},{"value":tabs.uploads},{"value":tabs.downloads},{"value":response.as_ref().map(|r|&r.0)},{"value":response.as_ref().map(|r|&r.1)},{"value":response.as_ref().map(|r|r.2)},chosen.unwrap_or(json!({"value":null})),{"value":chooser.map(|v|v.1)}]}))?;
            let Some(id) = result["result"]["objectId"].as_str() else {
                return Ok(None);
            };
            let meta=tab.call(&mut tabs.browser,"Runtime.callFunctionOn",json!({"objectId":id,"returnByValue":true,"functionDeclaration":"function(){return {kind:this.kind,href:this.href,name:this.name,label:this.label,native:this.native};}"}))?;
            let element=tab.call(&mut tabs.browser,"Runtime.callFunctionOn",json!({"objectId":id,"objectGroup":group,"functionDeclaration":"function(){return this.element;}"}))?;
            let Some(element) = element["result"]["objectId"].as_str() else {
                return Ok(None);
            };
            let described = tab.call(
                &mut tabs.browser,
                "DOM.describeNode",
                json!({"objectId":element}),
            )?;
            Ok(described["node"]["backendNodeId"]
                .as_u64()
                .map(|node| (meta["result"]["value"].clone(), node)))
        })();
        let _ = tab.call(
            &mut tabs.browser,
            "Runtime.releaseObjectGroup",
            json!({"objectGroup":group}),
        );
        let Some((meta, node)) = inspect.unwrap_or(None) else {
            return Ok(cleared);
        };
        if document(tabs, &tab.session)?.as_ref() != Some(&doc) {
            return Ok(cleared);
        }
        let site = url::Url::parse(&doc.url)
            .map_err(io::Error::other)?
            .origin();
        let href = meta["href"]
            .as_str()
            .map(url::Url::parse)
            .transpose()
            .map_err(io::Error::other)?;
        if href.as_ref().is_some_and(|u| u.origin() != site) {
            return Ok(cleared);
        }
        let (kind, role, action) = match meta["kind"].as_str() {
            Some("upload") if tabs.uploads => ("upload", "button", "upload"),
            Some("download") if tabs.downloads => ("download", "link", "click"),
            _ => return Ok(cleared),
        };
        if let Some(events) = tabs.browser.events.as_mut() {
            events.download = None;
        }
        let raw = meta["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .or_else(|| href.as_ref().and_then(|u| u.path_segments()?.next_back()));
        let cleaned = raw
            .unwrap_or("")
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .collect::<String>();
        let name = bounded(cleaned.trim(), 200);
        let label = bounded(meta["label"].as_str().unwrap_or(""), 256);
        let observation = Uuid::new_v4();
        let id = Uuid::new_v4();
        let reference = "p1:1";
        let expires = (Utc::now() + chrono::Duration::seconds(60))
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        let result = json!({"observationId":observation,"url":doc.url,"title":"","refs":[{"ref":reference,"role":role,"label":label,"actions":[action]}],
            "fileRequest":{"id":id,"kind":kind,"observationId":observation,"ref":reference,"origin":site.ascii_serialization(),"label":label,"suggestedName":(!name.is_empty()).then_some(name),"expiresAt":expires}});
        let field = if meta["native"] == true {
            "chooser"
        } else {
            "label"
        };
        *seen = Some(Observation {
            id: observation,
            operator: true,
            generation: 0,
            until: Instant::now() + Duration::from_secs(60),
            document: Some(doc),
            tab: tab.id,
            width: 0,
            height: 0,
            handles: HashMap::from([(
                reference.to_owned(),
                Handle {
                    node,
                    action,
                    link: kind == "download",
                    href: href.map(Into::into),
                },
            )]),
            gesture: Some(Binding { id, epoch, field }),
        });
        self.published = Some(id);
        Ok(result)
    }
}
