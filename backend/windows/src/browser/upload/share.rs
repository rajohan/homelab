//! Transfer the selected, still-visible file from its original document.
use super::*;
use homelab_browser::renderer::FILE_LINK;
#[derive(Default)]
pub(super) struct Outgoing {
    current: Option<Contents>,
    count: usize,
    total: usize,
}
struct Contents {
    target: Target,
    bytes: Vec<u8>,
    offset: usize,
}
impl Drop for Contents {
    fn drop(&mut self) {
        self.bytes.fill(0);
    }
}
impl Outgoing {
    pub(super) fn busy(&self) -> bool {
        self.current.is_some()
    }
    pub(super) fn clear(&mut self) {
        self.current = None;
    }
    pub(super) fn expire(&mut self) {
        if self
            .current
            .as_ref()
            .is_some_and(|file| Instant::now() >= file.target.until)
        {
            self.clear();
        }
    }
    pub(super) fn transfer(
        &mut self,
        p: &Page,
        method: &str,
        data: &Value,
        choice: &mut Option<Target>,
        check: impl Fn(&Target) -> Result<()>,
    ) -> Result<Value> {
        let result = (|| -> Result<Value> {
            match method {
                "downloadBegin" => {
                    if self.busy() || self.count >= 16 || self.total >= 4 * LIMIT {
                        return Err("No operator file selection".into());
                    }
                    let target = choice.take().ok_or("No operator file selection")?;
                    let href = target
                        .share_link
                        .as_ref()
                        .ok_or("No selected download link")?;
                    if runtime::guid(&data["observationId"])? != target.observation
                        || data["ref"] != target.reference
                    {
                        return Err("File selection changed".into());
                    }
                    check(&target)?;
                    let cap = LIMIT.min(4 * LIMIT - self.total);
                    let (_, context) = world(p)?;
                    const GROUP: &str = "homelab-confirmed-file";
                    let received = (|| -> Result<Vec<u8>> {
                        let object = resolve(p, target.node, context, GROUP)?;
                        check(&target)?;
                        let response = call(
                            p,
                            json!({"objectId":object,"functionDeclaration":FILE_LINK,"arguments":[value(json!(target.origin)),value(json!(cap)),value(json!(href)),value(true.into()),value(json!(data.get("chatApproval").is_some()))],"awaitPromise":true,"returnByValue":true}),
                        )?;
                        let data = response["value"]
                            .as_str()
                            .filter(|s| s.len() <= cap.div_ceil(3) * 4)
                            .ok_or("Selected file unavailable")?;
                        let bytes = STANDARD.decode(data)?;
                        if bytes.is_empty()
                            || bytes.len() > cap
                            || STANDARD.encode(&bytes) != data
                        {
                            return Err("Invalid file data".into());
                        }
                        Ok(bytes)
                    })();
                    let _ = devtools(
                        &p.view.core,
                        "Runtime.releaseObjectGroup",
                        json!({"objectGroup":GROUP}),
                    );
                    let bytes = received?;
                    check(&target)?;
                    let header = json!({"size":bytes.len(),"sha256":hex::encode(Sha256::digest(&bytes))});
                    self.count += 1;
                    self.total += bytes.len();
                    self.current = Some(Contents {
                        target,
                        bytes,
                        offset: 0,
                    });
                    Ok(header)
                }
                "downloadPart" => {
                    let download = self.current.as_mut().ok_or("No confirmed file")?;
                    check(&download.target)?;
                    let offset = download.offset;
                    if data["offset"].as_u64() != Some(offset as u64)
                        || offset >= download.bytes.len()
                    {
                        return Err("Invalid file offset".into());
                    }
                    let end = (offset + CHUNK).min(download.bytes.len());
                    let chunk = STANDARD.encode(&download.bytes[offset..end]);
                    download.offset = end;
                    Ok(json!({"offset":offset,"data":chunk}))
                }
                "downloadFinish" => {
                    let download = self.current.take().ok_or("No confirmed file")?;
                    check(&download.target)?;
                    if download.bytes.len() != download.offset {
                        return Err("Incomplete file".into());
                    }
                    Ok(json!({"accepted":true}))
                }
                _ => Err("Unknown download operation".into()),
            }
        })();
        if result.is_err() {
            self.clear();
        }
        result
    }
}
