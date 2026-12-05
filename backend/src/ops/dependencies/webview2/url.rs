/// The Windows packager and Mira accept the same fixed x64 CAB from Microsoft's CDN.
pub(super) fn valid(version: &str, url: &str) -> bool {
    const CDN: &str =
        "https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/";
    let Some((id, filename)) = url.strip_prefix(CDN).and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    version.split('.').count() == 4
        && version.split('.').all(|s| {
            !s.is_empty()
                && s.bytes().all(|b| b.is_ascii_digit())
                && s.parse::<u16>().is_ok()
        })
        && id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
        && filename == format!("Microsoft.WebView2.FixedVersionRuntime.{version}.x64.cab")
}
