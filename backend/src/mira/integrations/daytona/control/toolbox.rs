use super::{Provider, invalid, sandbox::Sandbox};
use crate::{Error, ops::http};
use chrono::{DateTime, Duration, Utc};
use reqwest::{Client, Method, RequestBuilder, header::HeaderValue};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(Clone, Copy)]
pub(in crate::mira::integrations::daytona) enum Scope {
    Files,
    Exec,
}
impl Scope {
    fn name(self) -> &'static str {
        match self {
            Self::Files => "toolbox:fs",
            Self::Exec => "toolbox:exec",
        }
    }
}
pub(in crate::mira::integrations::daytona) struct Toolbox {
    client: &'static Client,
    url: String,
    token: HeaderValue,
    expires: DateTime<Utc>,
}
#[derive(Deserialize)]
struct Access {
    access_token: String,
    operations: Vec<String>,
}
impl Provider<'_> {
    pub(in crate::mira::integrations::daytona) async fn toolbox(
        &self,
        sandbox: &Sandbox,
        scope: Scope,
    ) -> Result<Toolbox, Error> {
        if !sandbox.ready(self.target) {
            return Err(invalid());
        }
        let (proxy, expires) = sandbox.access()?;
        let path = format!("/sandboxes/{}/access-token", sandbox.id);
        let body = json!({"operations":[scope.name()],"ttl_seconds":60,"ports":[]});
        let issued = Utc::now();
        let access: Access = self
            .read(self.request(Method::POST, &path).json(&body))
            .await?;
        if access.operations.as_slice() != [scope.name()]
            || access.access_token.is_empty()
            || access.access_token.len() > 16_384
            || !access.access_token.bytes().all(|c| c.is_ascii_graphic())
        {
            return Err(invalid());
        }
        let mut token = HeaderValue::from_str(&format!("Bearer {}", access.access_token))
            .map_err(|_| invalid())?;
        token.set_sensitive(true);
        Ok(Toolbox {
            client: self.client,
            url: format!("{proxy}/{}", sandbox.id),
            token,
            expires: expires.min(issued + Duration::seconds(60)),
        })
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Process {
    id: String,
    kind: String,
    state: String,
    shell_command: String,
    tag: String,
    exit_code: Option<i32>,
}
fn id_ok(s: &str) -> bool {
    (1..=160).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
impl Process {
    fn matches(&self, job: Uuid, command: &str) -> bool {
        self.kind == "exec"
            && self.tag == job.to_string()
            && self.shell_command == command
            && id_ok(&self.id)
    }
}
pub(in crate::mira::integrations::daytona) struct Logs {
    pub stdout: String,
    pub stderr: String,
    pub combined: String,
}
impl Toolbox {
    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder, Error> {
        if Utc::now() + Duration::seconds(2) >= self.expires
            || (method != Method::GET
                && Utc::now() + Duration::seconds(30) >= self.expires)
        {
            return Err(Error::precondition(
                "The Daytona toolbox authorization is expiring.",
            ));
        }
        Ok(self
            .client
            .request(method, format!("{}{path}", self.url))
            .header(reqwest::header::AUTHORIZATION, self.token.clone()))
    }
    async fn json<T: serde::de::DeserializeOwned>(
        &self,
        r: RequestBuilder,
    ) -> Result<T, Error> {
        http::decode(r.send().await.map_err(|_| invalid())?, 256 * 1024)
            .await
            .map_err(|_| invalid())
    }
    pub(in crate::mira::integrations::daytona) async fn upload(
        &self,
        path: &str,
        bytes: Vec<u8>,
    ) -> Result<(), Error> {
        let data = reqwest::multipart::Form::new().part(
            "file",
            reqwest::multipart::Part::bytes(bytes).file_name("input"),
        );
        let response = self
            .request(Method::POST, "/files/upload")?
            .query(&[("path", path)])
            .multipart(data)
            .send()
            .await
            .map_err(|_| invalid())?;
        if !response.status().is_success() {
            return Err(invalid());
        }
        Ok(())
    }
    pub(in crate::mira::integrations::daytona) async fn download(
        &self,
        path: &str,
    ) -> Result<Vec<u8>, Error> {
        let res = self
            .request(Method::GET, "/files/download")?
            .query(&[("path", path)])
            .send()
            .await
            .map_err(|_| invalid())?;
        http::body(res, homelab_workspace::check::ARTIFACT_BYTES).await
    }
    pub(in crate::mira::integrations::daytona) async fn submit(
        &self,
        job: Uuid,
        command: &str,
    ) -> Result<String, Error> {
        let body =
            json!({"kind":"exec","shellCommand":command,"tag":job,"timeoutMs":600_000});
        let row: Process = self
            .json(self.request(Method::POST, "/processes")?.json(&body))
            .await?;
        if !row.matches(job, command) {
            return Err(invalid());
        }
        Ok(row.id)
    }
    pub(in crate::mira::integrations::daytona) async fn exit(
        &self,
        job: Uuid,
        id: &str,
        command: &str,
    ) -> Result<Option<i32>, Error> {
        if !id_ok(id) {
            return Err(invalid());
        }
        let p: Process = self
            .json(self.request(Method::GET, &format!("/processes/{id}"))?)
            .await?;
        if !p.matches(job, command) || p.id != id {
            return Err(invalid());
        }
        match p.state.as_str() {
            "terminal" => p.exit_code.map(Some).ok_or_else(invalid),
            "running" | "starting" | "provisioning" => Ok(None),
            _ => Err(invalid()),
        }
    }
    pub(in crate::mira::integrations::daytona) async fn logs(
        &self,
        id: &str,
    ) -> Result<Logs, Error> {
        if !id_ok(id) {
            return Err(invalid());
        }
        let mut out = Logs {
            stdout: String::new(),
            stderr: String::new(),
            combined: String::new(),
        };
        let mut cursor = String::new();
        for _ in 0..8 {
            let mut req = self
                .request(Method::GET, &format!("/processes/{id}/logs"))?
                .query(&[("encoding", "text"), ("limit", "1000")]);
            if !cursor.is_empty() {
                req = req.query(&[("cursor", &cursor)]);
            }
            let page: Value = self.json(req).await?;
            if page["truncatedHead"] != false {
                return Err(invalid());
            }
            for frame in page["frames"].as_array().ok_or_else(invalid)? {
                let raw = frame["data"].as_str().ok_or_else(invalid)?;
                if raw.contains('\0') || (out.combined.len() + raw.len()) * 2 > 128 * 1024
                {
                    return Err(invalid());
                }
                match frame["channel"].as_str() {
                    Some("stdout") => out.stdout.push_str(raw),
                    Some("stderr") => out.stderr.push_str(raw),
                    _ => return Err(invalid()),
                }
                out.combined.push_str(raw);
            }
            if page["eof"] == true {
                return Ok(out);
            }
            let next = page["nextCursor"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 4096 && *s != cursor)
                .ok_or_else(invalid)?;
            cursor = next.to_string();
        }
        Err(invalid())
    }
}
