use super::Result;
const UNSUPPORTED: &str = "This companion supports Windows and Linux.";
pub(super) async fn read(_: &str) -> Result<Option<Vec<u8>>> {
    Err(UNSUPPORTED)
}
pub(super) async fn save(_: &str, _: &[u8]) -> Result<()> {
    Err(UNSUPPORTED)
}
pub(super) async fn remove(_: &str) -> Result<()> {
    Err(UNSUPPORTED)
}
