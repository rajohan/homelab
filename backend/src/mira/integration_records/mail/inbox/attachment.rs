//! Verify a message attachment without persisting provider URLs or credentials.
use super::*;
use crate::attachments;

impl Detail {
    pub(in crate::mira::integration_records::mail) async fn attachment(
        &self,
        p: &Provider,
        attachment_id: &str,
    ) -> Result<(String, Vec<u8>), Error> {
        if !mail::valid_id(attachment_id) {
            return Err(Error::bad("Invalid attachment identifier."));
        }
        let listed = self
            .attachments
            .iter()
            .find(|f| {
                f.id == attachment_id && (1..=attachments::LIMIT).contains(&f.bytes)
            })
            .ok_or_else(|| Error::missing("Eligible message attachment not found."))?;
        #[derive(Deserialize)]
        struct Download {
            attachment_id: String,
            size: usize,
            download_url: String,
            expires_at: DateTime<Utc>,
        }
        let meta: Download = p
            .get(
                &[
                    "messages",
                    &self.message.message_id,
                    "attachments",
                    attachment_id,
                ],
                &[],
                false,
            )
            .await?
            .ok_or_else(http::failed)?;
        let url = reqwest::Url::parse(&meta.download_url).map_err(|_| http::failed())?;
        if meta.attachment_id != listed.id
            || meta.size != listed.bytes
            || meta.expires_at <= Utc::now()
            || meta.download_url.len() > 16000
            || url.scheme() != "https"
            || url.host_str() != Some("cdn.agentmail.to")
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            return Err(http::failed());
        }
        let response = http::client()?
            .get(url)
            .send()
            .await
            .map_err(|_| http::failed())?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(http::failed());
        }
        let bytes = http::body(response, listed.bytes).await?;
        if bytes.len() != listed.bytes {
            return Err(http::failed());
        }
        let raw = listed.name.rsplit(['/', '\\']).next().unwrap_or("");
        let safe = raw
            .chars()
            .filter(|c| {
                !c.is_control()
                    && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            .collect::<String>();
        let safe = Page::prefix(safe.trim().trim_matches('.'), 200).0;
        Ok((
            if safe.is_empty() { "attachment" } else { safe }.into(),
            bytes,
        ))
    }
}

/// Read the exact attachment selected in a verified browser. The same mailbox,
/// consent and content holds apply as when opening the message.
pub(crate) async fn read(
    pool: &PgPool,
    owner: &str,
    inbox: &str,
    message: &str,
    attachment: &str,
) -> Result<(String, Vec<u8>), Error> {
    let p = client::for_operator(owner)?;
    if p.inbox != inbox {
        return Err(Error::missing("This mailbox is no longer selected."));
    }
    let version = p.access(&mut *pool.acquire().await?).await?;
    let file = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        let original = Detail::fetch(&p, message).await?;
        if !original.message.available() {
            return Err(Error::missing("This message is unavailable."));
        }
        original.attachment(&p, attachment).await
    })
    .await
    .map_err(|_| http::failed())??;
    if p.access(&mut *pool.acquire().await?).await? != version {
        return Err(paused());
    }
    Ok(file)
}
