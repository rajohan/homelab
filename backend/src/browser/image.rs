use crate::Error;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Deserialize;
#[derive(Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Image<'a> {
    #[schemars(extend("const" = "image"))]
    r#type: &'a str,
    #[schemars(extend("enum" = ["image/png", "image/jpeg"]))]
    media_type: &'a str,
    #[schemars(length(max = 2796204))]
    data: &'a str,
}
pub(crate) fn validate(
    kind: &str,
    mime: &str,
    data: &str,
    width: usize,
    height: usize,
) -> Result<(), Error> {
    let invalid = || Error::bad("Invalid browser or desktop image.");
    let signature: &[u8] = match mime {
        "image/png" => b"\x89PNG\r\n\x1a\n",
        "image/jpeg" => b"\xff\xd8\xff",
        _ => return Err(invalid()),
    };
    if kind != "image"
        || data.len() > 2_796_204
        || !(1..=8192).contains(&width)
        || !(1..=8192).contains(&height)
        || width * height > 16_777_216
    {
        return Err(invalid());
    }
    let bytes = STANDARD.decode(data).map_err(|_| invalid())?;
    if bytes.len() > 2 << 20 || !bytes.starts_with(signature) {
        return Err(invalid());
    }
    let size = imagesize::blob_size(&bytes).map_err(|_| invalid())?;
    if (size.width, size.height) != (width, height) {
        return Err(invalid());
    }
    Ok(())
}
#[cfg(unix)]
impl Image<'_> {
    pub(crate) fn check(&self, width: usize, height: usize) -> Result<(), Error> {
        validate(self.r#type, self.media_type, self.data, width, height)
    }
}
