use super::{Error, Provider, invalid};
use reqwest::header::HeaderValue;
use serde::{Deserialize, Deserializer, Serialize, de};
use serde_json::{Value, json};
use uuid::Uuid;

const METADATA_BYTES: usize = 2 << 20;

pub(in crate::mira) fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.split('-').all(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

#[derive(Serialize)]
#[serde(transparent)]
struct Text<const MAX: usize>(String);
impl<'de, const MAX: usize> Deserialize<'de> for Text<MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if s.encode_utf16().count() > MAX {
            return Err(de::Error::custom("Invalid here.now text length."));
        }
        Ok(Self(s))
    }
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Personal,
    Org,
}
#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Active,
    Suspended,
    Deleted,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Role {
    Admin,
    Member,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::mira) struct Account {
    account_id: Uuid,
    #[serde(rename = "type")]
    kind: Kind,
    display_name: Text<256>,
    status: Status,
    provisioning_status: Text<64>,
    role: Role,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accounts {
    accounts: Vec<Account>,
    current_account_id: Option<Uuid>,
    selector_error: Option<Value>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Site {
    slug: String,
    status: Text<64>,
    #[serde(deserialize_with = "Option::deserialize")]
    current_version_id: Option<Text<128>>,
    #[serde(deserialize_with = "Option::deserialize")]
    pending_version_id: Option<Text<128>>,
    updated_at: Text<100>,
    #[serde(deserialize_with = "Option::deserialize")]
    expires_at: Option<Text<100>>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    path: Text<1024>,
    size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_type: Option<Text<200>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Details {
    #[serde(flatten)]
    site: Site,
    display_name: Option<Text<80>>,
    display_description: Option<Text<280>>,
    #[serde(deserialize_with = "Option::deserialize")]
    current_version_source: Option<Text<128>>,
    #[serde(deserialize_with = "Option::deserialize")]
    current_version_created_at: Option<Text<100>>,
    manifest: Vec<File>,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    AnyoneWithLink,
    Password,
    Restricted,
    AccountMembers,
}
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rules {
    mode: Mode,
    access_policy_version: u64,
    allowed_emails: Vec<Text<320>>,
    allowed_domains: Vec<Text<255>>,
}
impl Provider {
    pub(in crate::mira) async fn account(
        &self,
        key: &HeaderValue,
    ) -> Result<Account, Error> {
        let lists: Accounts = self.get(key, "accounts", METADATA_BYTES).await?;
        let chosen = Uuid::parse_str(&self.account).map_err(|_| invalid())?;
        if lists.selector_error.is_some()
            || lists.accounts.len() > 1000
            || lists.current_account_id != Some(chosen)
        {
            return Err(invalid());
        }
        let mut accounts = lists
            .accounts
            .into_iter()
            .filter(|a| a.account_id == chosen);
        let result = accounts.next().ok_or_else(invalid)?;
        if accounts.next().is_some() || result.status != Status::Active {
            return Err(invalid());
        }
        Ok(result)
    }
    pub(super) async fn sites(&self, key: &HeaderValue) -> Result<Value, Error> {
        #[derive(Deserialize)]
        struct Sites {
            publishes: Vec<Site>,
        }
        let Sites { mut publishes } = self.get(key, "publishes", METADATA_BYTES).await?;
        if publishes.len() > 5000 || !publishes.iter().all(|s| valid_slug(&s.slug)) {
            return Err(invalid());
        }
        let truncated = publishes.len() > 50;
        publishes.truncate(50);
        let sites = publishes
            .into_iter()
            .map(|site| {
                let url = format!("https://{}.here.now/", site.slug);
                let mut item = serde_json::to_value(site)?;
                item["url"] = json!(url);
                Ok::<_, Error>(item)
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(json!({"sites":sites,"truncated":truncated}))
    }
    pub(in crate::mira) async fn site(
        &self,
        key: &HeaderValue,
        slug: &str,
    ) -> Result<Value, Error> {
        if !valid_slug(slug) {
            return Err(invalid());
        }
        let path = format!("publish/{slug}");
        let mut d: Details = self.get(key, &path, METADATA_BYTES).await?;
        if d.site.slug != slug
            || d.manifest.len() > 5000
            || d.manifest.iter().any(|f| {
                f.hash
                    .as_deref()
                    .is_some_and(|h| !crate::mira::proposals::valid_hash(h))
            })
        {
            return Err(invalid());
        }
        #[derive(Deserialize)]
        struct Access {
            access: Rules,
        }
        let Access { mut access } =
            self.get(key, &format!("{path}/access"), 8 << 20).await?;
        let emails = access.allowed_emails.len();
        let domains = access.allowed_domains.len();
        if emails > 10000 || domains > 10000 {
            return Err(invalid());
        }
        let manifest_truncated = d.manifest.len() > 100;
        d.manifest.truncate(100);
        access.allowed_emails.truncate(100);
        access.allowed_domains.truncate(100);
        let mut a = serde_json::to_value(access)?;
        a["allowedEmailCount"] = json!(emails);
        a["allowedDomainCount"] = json!(domains);
        a["allowedEmailsTruncated"] = json!(emails > 100);
        a["allowedDomainsTruncated"] = json!(domains > 100);
        let mut result = serde_json::to_value(d)?;
        result["manifestTruncated"] = json!(manifest_truncated);
        result["url"] = json!(format!("https://{slug}.here.now/"));
        result["access"] = a;
        Ok(result)
    }
}
