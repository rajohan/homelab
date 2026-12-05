//! Read the hyperlink or cursor at the signed-in operator's point in the displayed renderer.
use super::{
    page::{Page, Result, devtools},
    runtime,
};
use serde_json::{Value, json};
use uuid::Uuid;

enum Property {
    Link,
    Cursor,
}
const HREF: &str = r#"function(){
            let el=this.nodeType===1?this:this.parentElement;
            while(el){
                const link=el.closest('a[href],area[href]');
                if(link){try{return new URL(link.getAttribute('href'),link.baseURI).href}catch{return null}}
                el=el.getRootNode().host;
            }return null;
        }"#;
// CSS auto depends on the glyph under the pointer, not just the element's box.
const CURSOR: &str = r#"function(x,y) {
        const el=this.nodeType===1?this:this.parentElement;
        if (!el) return 'default';
        const style=getComputedStyle(el);
        const keyword=style.cursor.match(/([a-z-]+)$/)?.[1];
        if (keyword && keyword!=='auto') return keyword;
        if (el.closest('a[href],area[href]')) return 'pointer';
        const text=style.writingMode.startsWith('vertical')?'vertical-text':'text';
        if (el.isContentEditable) return text;
        if (style.userSelect==='none' || el.closest('button,select,option')) return 'default';
        const frames=[];
        for(let w=window;w!==w.top;w=w.parent){
            const frame=w.frameElement;
            if (!frame) return 'default';
            frames.push(frame);
        }
        for(const frame of frames.reverse()){
            const r=frame.getBoundingClientRect();
            x=(x-r.left)*frame.offsetWidth/r.width-frame.clientLeft;
            y=(y-r.top)*frame.offsetHeight/r.height-frame.clientTop;
        }
        const doc=el.ownerDocument,root=el.getRootNode();
        const caret=doc.caretPositionFromPoint(x,y,{shadowRoots:root.host?[root]:[]});
        const node=caret?.offsetNode;
        if(node?.nodeType!==3 || !el.contains(node)) return 'default';
        const i=caret.offset, range=doc.createRange();
        range.setStart(node,Math.max(0,i-1));
        range.setEnd(node,Math.min(node.length,i+1));
        return Array.from(range.getClientRects()).some(r=>x>=r.left && x<r.right && y>=r.top && y<r.bottom)?text:'default';
    }"#;

pub fn link(page: &Page, data: &Value, frame: (u32, u32)) -> Result<Value> {
    let point = |field: &str, limit: u32| {
        data[field]
            .as_u64()
            .filter(|n| *n < u64::from(limit))
            .ok_or("Point outside displayed frame")
    };
    let (x, y) = (point("x", frame.0)?, point("y", frame.1)?);
    let core = &page.view.core;
    let metrics = devtools(core, "Page.getLayoutMetrics", json!({}))?;
    let scaled = |axis: &str, pixel: u64, pixels: u32| -> Result<i32> {
        let size = metrics["cssVisualViewport"][axis]
            .as_f64()
            .filter(|s| s.is_finite() && *s > 0. && *s <= f64::from(i32::MAX))
            .ok_or("Invalid viewport")?;
        Ok((pixel as f64 * size / f64::from(pixels)).floor() as i32)
    };
    let x = scaled("clientWidth", x, frame.0)?;
    let y = scaled("clientHeight", y, frame.1)?;
    let href = at_point(page, (f64::from(x), f64::from(y)), Property::Link)?;
    Ok(json!({"link":href.filter(|url| runtime::website(url))}))
}

pub fn cursor(page: &Page, css: (f64, f64)) -> String {
    let keyword = at_point(page, css, Property::Cursor).ok().flatten();
    homelab_browser::cursor_keyword(keyword.as_deref().unwrap_or("default")).to_owned()
}

fn at_point(
    page: &Page,
    (x, y): (f64, f64),
    property: Property,
) -> Result<Option<String>> {
    let core = &page.view.core;
    let hit = devtools(
        core,
        "DOM.getNodeForLocation",
        json!({"x":x.floor() as i32,"y":y.floor() as i32}),
    )?;
    let (Some(node), Some(frame)) =
        (hit["backendNodeId"].as_i64(), hit["frameId"].as_str())
    else {
        return Ok(None);
    };
    let world = devtools(
        core,
        "Page.createIsolatedWorld",
        json!({"frameId":frame,"worldName":"homelab-browser-context"}),
    )?;
    let group = format!("context-{}", Uuid::new_v4());
    let read = (|| -> Result<Option<String>> {
        let target = devtools(
            core,
            "DOM.resolveNode",
            json!({"backendNodeId":node,"executionContextId":world["executionContextId"],"objectGroup":group}),
        )?;
        let object = target["object"]["objectId"]
            .as_str()
            .ok_or("Page target changed")?;
        let read = match property {
            Property::Link => HREF,
            Property::Cursor => CURSOR,
        };
        let result = devtools(
            core,
            "Runtime.callFunctionOn",
            json!({"objectId":object,"returnByValue":true,"functionDeclaration":read,"arguments":[{"value":x},{"value":y}]}),
        )?;
        Ok(result["result"]["value"].as_str().map(str::to_owned))
    })();
    devtools(
        core,
        "Runtime.releaseObjectGroup",
        json!({"objectGroup":group}),
    )?;
    read
}
