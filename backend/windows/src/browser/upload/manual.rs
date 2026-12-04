//! A human selects one visible file field or link in the chat menu and confirms the transfer.
use super::*;

const LIST: &str = r#"function(observation, uploads, downloads, approvedOrigin) {
    if (approvedOrigin !== null && location.origin !== approvedOrigin) return [];
    const entries = [];
    const rows = [];
    const visible = element => !element.closest('[inert],[aria-hidden="true" i],[aria-disabled="true" i]') &&
        element.checkVisibility({opacityProperty:true, visibilityProperty:true}) &&
        [...element.getClientRects()].some(rect => {
            const l=Math.max(rect.left,0), r=Math.min(rect.right,innerWidth);
            const t=Math.max(rect.top,0), b=Math.min(rect.bottom,innerHeight);
            return r>l && b>t && element.contains(document.elementFromPoint((l+r)/2,(t+b)/2));
        });
    const nodes=document.querySelectorAll('input[type=file],a[href]');
    for (let i=0; i<Math.min(nodes.length,2048) && entries.length<100; i++) {
        const el=nodes[i];
        if (!visible(el)) continue;
        const upload=el instanceof HTMLInputElement;
        let href=null, form=null;
        if (upload) {
            if (!uploads || el.type!=='file' || el.matches(':disabled')) continue;
            form=el.form?.action ?? null;
            if (form && URL.parse(form)?.origin!==location.origin) continue;
        } else {
            if (!downloads || !(el instanceof HTMLAnchorElement)) continue;
            const url=URL.parse(el.href);
            if (!url || url.protocol!=='https:' || url.origin!==location.origin || url.username || url.password) continue;
            href=url.href;
            if (href.length>2048) continue;
            if (approvedOrigin !== null && (url.search || url.hash)) continue;
        }
        const label=(el.getAttribute('aria-label') || (upload
            ? [...el.labels].find(label=>label.checkVisibility())?.innerText : el.innerText) ||
            el.title || (approvedOrigin !== null ? el.download : upload?'Choose file':'Download link')).trim();
        if (approvedOrigin !== null && (upload || !label || !(el.hasAttribute('download') ||
            /\.(?:pdf|txt|md|markdown|csv|png|jpe?g|webp)$/i.test(URL.parse(href).pathname)))) continue;
        entries.push({el,href,form});
        rows.push({upload,label:Array.from(label).slice(0,256).join(''),href});
    }
    globalThis.homelabOperatorFileMenu={observation,entries,visible};
    return rows;
}"#;
const SELECT: &str = r#"function(observation,index) {
    const state=globalThis.homelabOperatorFileMenu;
    delete globalThis.homelabOperatorFileMenu;
    if (!state || state.observation!==observation) return null;
    const row=state.entries[index];
    if (!row || !row.el.isConnected || !state.visible(row.el)) return null;
    if (row.href===null) {
        if (!(row.el instanceof HTMLInputElement) || row.el.type!=='file' ||
            row.el.matches(':disabled') || (row.el.form?.action ?? null)!==row.form) return null;
        globalThis.homelabConfirmedFileInput={row,visible:state.visible};
    } else if (!(row.el instanceof HTMLAnchorElement) || row.el.href!==row.href) return null;
    return row.el;
}"#;

pub(super) fn confirmed_input(p: &Page, object: &str) -> Result<bool> {
    Ok(call(
        p,
        json!({"objectId":object,"functionDeclaration":
        "function(){const s=globalThis.homelabConfirmedFileInput;delete globalThis.homelabConfirmedFileInput;return !!s&&this===s.row.el&&s.visible(this)&&(this.form?.action??null)===s.row.form;}",
        "returnByValue":true}),
    )?["value"]
        == true)
}

pub(super) struct Menu {
    tab: Uuid,
    doc: Uuid,
    epoch: Uuid,
    observation: Uuid,
    origin: String,
    choices: Vec<(String, Option<String>)>,
    until: Instant,
}

impl Menu {
    pub(super) fn observe(
        p: &Page,
        epoch: Uuid,
        observation: Uuid,
        generation: u64,
        uploads: bool,
        downloads: bool,
        approved_origin: Option<&str>,
    ) -> Result<(Self, Value)> {
        let doc = p.document.get();
        let origin = url::Url::parse(&p.source()?)?
            .origin()
            .ascii_serialization();
        let (_, context) = world(p)?;
        let rows = call(
            p,
            json!({"executionContextId":context, "functionDeclaration":LIST,
            "arguments":[value(json!(observation)),value(json!(uploads)),value(json!(downloads)),value(json!(approved_origin))],"returnByValue":true}),
        )?;
        let rows = rows["value"]
            .as_array()
            .filter(|r| r.len() <= 100)
            .ok_or("Invalid file menu")?;
        let mut choices = Vec::with_capacity(rows.len());
        let mut refs = Vec::with_capacity(rows.len());
        for (i, row) in rows.iter().enumerate() {
            let upload = row["upload"].as_bool().ok_or("Invalid file menu")?;
            let link = row["href"].as_str();
            if upload != (link.is_none()) || upload && !uploads || !upload && !downloads {
                return Err("File menu changed".into());
            }
            if let Some(href) = link {
                let url = url::Url::parse(href)?;
                if url.scheme() != "https"
                    || url.origin().ascii_serialization() != origin
                    || !url.username().is_empty()
                    || url.password().is_some()
                {
                    return Err("File link changed".into());
                }
            }
            let label = super::super::readable::bounded(
                row["label"].as_str().ok_or("Invalid file label")?,
                256,
            );
            let reference = format!("p{generation}:{i}");
            refs.push(if approved_origin.is_some() {
                json!({"ref":reference,"label":label})
            } else {
                json!({"ref":reference,"role":if upload{"button"}else{"link"},"label":label,"actions":[if upload{"upload"}else{"click"}]})
            });
            choices.push((reference, link.map(str::to_owned)));
        }
        Ok((
            Self {
                tab: p.id,
                doc,
                epoch,
                observation,
                origin,
                choices,
                until: Instant::now()
                    + Duration::from_secs(if approved_origin.is_some() {
                        10
                    } else {
                        60
                    }),
            },
            Value::Array(refs),
        ))
    }

    pub(super) fn matches(&self, input: &Value) -> bool {
        input["observationId"] == json!(self.observation)
    }
    pub(super) fn select(
        self,
        p: &Page,
        epoch: Uuid,
        input: &Value,
        upload: bool,
    ) -> Result<Target> {
        if self.tab != p.id
            || self.doc != p.document.get()
            || self.epoch != epoch
            || Instant::now() >= self.until
            || !self.matches(input)
            || url::Url::parse(&p.source()?)?
                .origin()
                .ascii_serialization()
                != self.origin
        {
            return Err("File menu expired".into());
        }
        let index = self
            .choices
            .iter()
            .position(|(id, href)| input["ref"] == *id && href.is_none() == upload)
            .ok_or("Choose a matching file menu item")?;
        let (_, context) = world(p)?;
        const GROUP: &str = "homelab-operator-file-menu";
        let node = (|| -> Result<i64> {
            let object = call(
                p,
                json!({"executionContextId":context,"objectGroup":GROUP,"functionDeclaration":SELECT,
                "arguments":[value(json!(self.observation)),value(json!(index))]}),
            )?;
            let object = object["objectId"]
                .as_str()
                .ok_or("File menu item changed")?;
            let node = devtools(
                &p.view.core,
                "DOM.describeNode",
                json!({"objectId":object,"depth":0}),
            )?;
            node["node"]["backendNodeId"]
                .as_i64()
                .ok_or_else(|| "File menu item changed".into())
        })();
        let _ = devtools(
            &p.view.core,
            "Runtime.releaseObjectGroup",
            json!({"objectGroup":GROUP}),
        );
        let (reference, href) = self
            .choices
            .into_iter()
            .nth(index)
            .ok_or("File menu item changed")?;
        Ok(Target {
            tab: self.tab,
            doc: self.doc,
            epoch,
            origin: self.origin,
            node: node?,
            chooser: false,
            direct_ref: None,
            share_link: href,
            notice: Uuid::new_v4(),
            observation: self.observation,
            reference,
            until: self.until,
        })
    }
}
