use super::{Result, SERVICE};
use secret_service::{EncryptionType, Item, SecretService};
use std::collections::HashMap;

const UNAVAILABLE: &str = "The Linux Secret Service is unavailable.";
fn attributes(account: &str) -> HashMap<&str, &str> {
    // Keep existing enrollments from previous releases readable with the same exact attributes.
    HashMap::from([
        ("xdg:schema", "com.oven-sh.bun.Secret"),
        ("service", SERVICE),
        ("account", account),
    ])
}
async fn service() -> Result<SecretService<'static>> {
    SecretService::connect(EncryptionType::Dh)
        .await
        .map_err(|_| UNAVAILABLE)
}
async fn find<'a>(
    service: &'a SecretService<'_>,
    account: &str,
) -> Result<Vec<Item<'a>>> {
    let found = service
        .search_items(attributes(account))
        .await
        .map_err(|_| UNAVAILABLE)?;
    for item in &found.locked {
        item.unlock().await.map_err(|_| UNAVAILABLE)?;
    }
    Ok(found.unlocked.into_iter().chain(found.locked).collect())
}
pub(super) async fn read(account: &str) -> Result<Option<Vec<u8>>> {
    let service = service().await?;
    let entries = find(&service, account).await?;
    match entries.as_slice() {
        [] => Ok(None),
        [item] => item.get_secret().await.map(Some).map_err(|_| UNAVAILABLE),
        _ => Err(super::INVALID),
    }
}
pub(super) async fn save(account: &str, bytes: &[u8]) -> Result<()> {
    let service = service().await?;
    let collection = service
        .get_default_collection()
        .await
        .map_err(|_| UNAVAILABLE)?;
    if collection.is_locked().await.map_err(|_| UNAVAILABLE)? {
        collection.unlock().await.map_err(|_| UNAVAILABLE)?;
    }
    collection
        .create_item(
            &format!("{SERVICE}/{account}"),
            attributes(account),
            bytes,
            false,
            "text/plain",
        )
        .await
        .map_err(|_| UNAVAILABLE)?;
    Ok(())
}
pub(super) async fn remove(account: &str) -> Result<()> {
    let service = service().await?;
    for item in find(&service, account).await? {
        item.delete().await.map_err(|_| UNAVAILABLE)?;
    }
    Ok(())
}
