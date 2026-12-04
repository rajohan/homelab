//! Resolve the hyperlink at the signed-in operator's context-menu point in the last displayed frame.
use super::{
    page::{Page, Result, devtools},
    runtime,
};
use serde_json::{Value, json};
use uuid::Uuid;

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
    let hit = devtools(
        core,
        "DOM.getNodeForLocation",
        json!({"x":scaled("clientWidth",x,frame.0)?,"y":scaled("clientHeight",y,frame.1)?}),
    )?;
    let (Some(node), Some(frame)) =
        (hit["backendNodeId"].as_i64(), hit["frameId"].as_str())
    else {
        return Ok(json!({"link":null}));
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
        const HREF: &str = r#"function(){
            let el=this.nodeType===1?this:this.parentElement;
            while(el){
                const link=el.closest('a[href],area[href]');
                if(link){try{return new URL(link.getAttribute('href'),link.baseURI).href}catch{return null}}
                el=el.getRootNode().host;
            }return null;
        }"#;
        let result = devtools(
            core,
            "Runtime.callFunctionOn",
            json!({"objectId":object,"returnByValue":true,"functionDeclaration":HREF}),
        )?;
        Ok(result["result"]["value"]
            .as_str()
            .filter(|url| runtime::website(url))
            .map(str::to_owned))
    })();
    devtools(
        core,
        "Runtime.releaseObjectGroup",
        json!({"objectGroup":group}),
    )?;
    Ok(json!({"link":read?}))
}
