use super::*;
use crate::mail::{binding_hash, valid_id};
use crate::ops::http;
use reqwest::Url;
use serde::de::DeserializeOwned;

pub(in crate::mira) struct Provider {
    pub(super) owner: String,
    pub(super) inbox: String,
    pub(super) hash: String,
    base: Url,
    read: String,
    send: Option<String>,
}

impl Provider {
    pub(in crate::mira) fn configured() -> Result<Option<Self>, Error> {
        let setting = |key: &str| {
            std::env::var(format!("HOMELAB_MIRA_AGENTMAIL_{key}"))
                .ok()
                .filter(|s| !s.is_empty())
        };
        let send = setting("SEND_API_KEY");
        let read = setting("API_KEY");
        if read.is_none() && send.is_none() {
            return Ok(None);
        }
        let invalid = || {
            Error::precondition(
                "AgentMail needs an explicitly configured inbox, account and credential.",
            )
        };
        let valid_key = |key: &str| {
            (20..=2048).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_graphic())
        };
        let read = read.filter(|s| valid_key(s)).ok_or_else(invalid)?;
        if send.as_deref().is_some_and(|s| !valid_key(s)) {
            return Err(invalid());
        }
        let inbox = setting("INBOX")
            .filter(|s| valid_id(s))
            .ok_or_else(invalid)?;
        let owner = setting("OWNER")
            .filter(|s| valid_id(s))
            .ok_or_else(invalid)?;
        let hash = binding_hash(&owner, &inbox);
        Ok(Some(Self {
            owner,
            inbox,
            hash,
            read,
            send,
            base: Url::parse("https://api.agentmail.to/v0/inboxes/")
                .expect("fixed provider origin"),
        }))
    }
    pub(in crate::mira) fn heartbeat(&self) -> Value {
        json!({"owner":self.owner,"bindingHash":self.hash,"key":"agentmail","sendConfigured":self.can_send()})
    }
    pub(super) fn can_send(&self) -> bool {
        self.send.is_some()
    }
    fn url(&self, suffix: &[&str]) -> Result<Url, Error> {
        let mut url = self.base.clone();
        // WHATWG URL normalizes dot segments; never let an opaque provider ID change the route.
        if std::iter::once(&self.inbox[..])
            .chain(suffix.iter().copied())
            .any(|s| matches!(s, "." | ".."))
        {
            return Err(http::failed());
        }
        url.path_segments_mut()
            .map_err(|_| http::failed())?
            .pop_if_empty()
            .push(&self.inbox)
            .extend(suffix);
        Ok(url)
    }
    pub(super) async fn get<T: DeserializeOwned>(
        &self,
        suffix: &[&str],
        params: &[(&str, &str)],
        missing_allowed: bool,
    ) -> Result<Option<T>, Error> {
        let response = http::client()?
            .get(self.url(suffix)?)
            .query(params)
            .bearer_auth(&self.read)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|_| http::failed())?;
        if missing_allowed && response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(http::decode(response, 2_097_152).await?))
    }
    pub(super) async fn latest(&self, thread: &str) -> Result<String, Error> {
        #[derive(Deserialize)]
        struct Thread {
            inbox_id: String,
            thread_id: String,
            last_message_id: String,
        }
        let result: Thread = self
            .get(&["threads", thread], &[("limit", "1")], false)
            .await?
            .ok_or_else(http::failed)?;
        if result.thread_id != thread
            || result.inbox_id != self.inbox
            || !valid_id(&result.last_message_id)
        {
            return Err(http::failed());
        }
        Ok(result.last_message_id)
    }
    pub(super) async fn send(
        &self,
        id: Uuid,
        reply: Option<&str>,
        body: Vec<u8>,
    ) -> Result<(String, String), Error> {
        #[derive(Deserialize)]
        struct Ack {
            message_id: String,
            thread_id: String,
        }
        let url = match reply {
            Some(reply) => self.url(&["messages", reply, "reply"])?,
            None => self.url(&["messages", "send"])?,
        };
        let response = http::client()?
            .post(url)
            .bearer_auth(self.send.as_deref().ok_or_else(http::failed)?)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("Idempotency-Key", format!("mira-mail-{id}"))
            .body(body)
            .send()
            .await
            .map_err(|_| http::failed())?;
        let ack: Ack = http::decode(response, 65_536).await?;
        if !valid_id(&ack.message_id) || !valid_id(&ack.thread_id) {
            return Err(http::failed());
        }
        Ok((ack.message_id, ack.thread_id))
    }
}
