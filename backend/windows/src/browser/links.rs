//! Ordinary page links from one model-controlled document. No page event is dispatched.
use super::{
    page::{Page, Result},
    readable, runtime,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Instant;
use url::Url;
use uuid::Uuid;

const EXPIRED: &str = "The observed page link is no longer available.";
const RENDERER: &str = r#"function(observation, target) {
    function describe(a) {
        if (!(a instanceof HTMLAnchorElement) || !a.isConnected || a.ownerDocument !== document ||
            a.closest('form,button,[contenteditable]:not([contenteditable=false i]),[inert],[hidden],[aria-hidden=true i],[aria-disabled=true i]') ||
            a.matches('[download],[ping],[onclick],[role]:not([role=link i])') ||
            !a.checkVisibility({opacityProperty:true,visibilityProperty:true})) return null;
        const where=(a.getAttribute('target') ?? document.querySelector('base[target]')?.target ?? '').toLowerCase();
        if (where && where !== '_self') return null;
        const u=URL.parse(a.href);
        if (!u || u.protocol !== 'https:' || u.origin !== location.origin || u.username || u.password ||
            u.href.includes('?') || u.href.includes('#') || u.href.length>2048 || u.href===location.href) return null;
        const tail=u.pathname.split('/').pop();
        if (tail.includes('.') && !/\.html?$/i.test(tail)) return null;
        const visible=[...a.getClientRects()].some(r=>{
            const l=Math.max(0,r.left), t=Math.max(0,r.top), b=Math.min(innerHeight,r.bottom), x=Math.min(innerWidth,r.right);
            return x>l && b>t && a.contains(document.elementFromPoint((x+l)/2,(t+b)/2));
        });
        const label=visible && a.innerText.trim().replace(/\s+/g,' ');
        if (!label || label.length>120 || /[\u0000-\u001f\u007f]/.test(label)) return null;
        return {url:u.href,label};
    }
    if (target === null) {
        const rows=[], entries=new Map(), utf8=new TextEncoder();
        let bytes=0;
        const anchors=document.querySelectorAll('a[href]');
        for(let i=0;i<Math.min(2048,anchors.length) && rows.length<24;i++) {
            const a=anchors[i], row=describe(a);
            if (!row || entries.has(row.url)) continue;
            const size=utf8.encode(row.url).length+utf8.encode(row.label).length;
            if (bytes+size>24*1024) break;
            bytes+=size;
            entries.set(row.url,{a,label:row.label});
            rows.push(row);
        }
        globalThis.homelabPageLinks={observation,entries};
        return rows;
    }
    const menu=globalThis.homelabPageLinks;
    delete globalThis.homelabPageLinks;
    const chosen=menu?.observation===observation && menu.entries.get(target);
    const row=chosen && describe(chosen.a);
    return !!row && row.url===target && row.label===chosen.label;
}"#;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    url: String,
    label: String,
}

pub(super) struct Links {
    observation: Uuid,
    tab: Uuid,
    document: Uuid,
    source: String,
    version: u64,
    until: Instant,
    context: i64,
    urls: Vec<String>,
}

impl Links {
    pub(super) fn observe(
        page: &Page,
        result: &mut Value,
        version: u64,
        until: Instant,
        current: &impl Fn() -> bool,
    ) -> Result<Option<Self>> {
        let source = page.source()?;
        let site = Url::parse(&source)?;
        if site.scheme() != "https" || !page.loaded.get() {
            return Ok(None);
        }
        let document = page.document.get();
        let observation = runtime::guid(&result["observationId"])?;
        let context =
            readable::world(page, &source, "homelab-page-links", until, current)?;
        let data = readable::call(
            page,
            "Runtime.callFunctionOn",
            json!({"executionContextId":context,"functionDeclaration":RENDERER,"arguments":[{"value":observation},{"value":null}],"returnByValue":true}),
            until,
            current,
        )?;
        let value = &data["result"]["value"];
        let rows = Vec::<Link>::deserialize(value)?;
        if rows.len() > 24
            || rows
                .iter()
                .map(|r| r.url.len() + r.label.len())
                .sum::<usize>()
                > 24 * 1024
            || !current()
            || page.document.get() != document
            || page.source()? != source
        {
            return Err(EXPIRED.into());
        }
        if rows.is_empty() {
            return Ok(None);
        }
        let mut urls = Vec::with_capacity(rows.len());
        for row in rows {
            let url = Url::parse(&row.url)?;
            if !runtime::website(&row.url)
                || url.as_str() != row.url
                || url.origin() != site.origin()
                || url.query().is_some()
                || url.fragment().is_some()
                || row.url.len() > 2048
                || row.label.trim().is_empty()
                || row.label.encode_utf16().count() > 120
                || row.label.chars().any(char::is_control)
                || urls.contains(&row.url)
            {
                return Err(EXPIRED.into());
            }
            urls.push(row.url);
        }
        result["pageLinks"] = value.clone();
        Ok(Some(Self {
            observation,
            tab: page.id,
            document,
            source,
            version,
            until,
            context,
            urls,
        }))
    }

    pub(super) fn confirm(
        self,
        page: &Page,
        raw: &str,
        version: u64,
        current: impl Fn() -> bool,
    ) -> Result<Url> {
        let valid = || {
            current()
                && Instant::now() < self.until
                && page.loaded.get()
                && page.document.get() == self.document
        };
        if page.id != self.tab
            || self.version != version
            || !valid()
            || page.source()? != self.source
            || !self.urls.iter().any(|url| url == raw)
        {
            return Err(EXPIRED.into());
        }
        let data = readable::call(
            page,
            "Runtime.callFunctionOn",
            json!({"executionContextId":self.context,"functionDeclaration":RENDERER,"arguments":[{"value":self.observation},{"value":raw}],"returnByValue":true}),
            self.until,
            &valid,
        )?;
        if data["result"]["value"] != true || !valid() || page.source()? != self.source {
            return Err(EXPIRED.into());
        }
        Ok(Url::parse(raw)?)
    }
}
