use super::*;
use std::collections::HashSet;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 40))]
    pub(super) page: u32,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Pull {
    #[schemars(range(min = 1, max = 9007199254740991_u64))]
    number: u64,
    #[serde(default = "one")]
    #[schemars(range(min = 1, max = 10))]
    page: u32,
}
fn one() -> u32 {
    1
}

#[derive(Deserialize, PartialEq)]
struct Repository {
    id: u64,
    full_name: String,
}
#[derive(Deserialize, PartialEq)]
struct Branch {
    #[serde(rename = "ref")]
    name: String,
    sha: String,
    repo: Option<Repository>,
}
#[derive(Deserialize, PartialEq)]
struct Author {
    id: u64,
    login: String,
}
#[derive(Deserialize, PartialEq)]
pub(super) struct PullRecord {
    number: u64,
    html_url: String,
    title: String,
    body: Option<String>,
    state: String,
    draft: bool,
    user: Option<Author>,
    head: Branch,
    base: Branch,
    updated_at: chrono::DateTime<chrono::FixedOffset>,
}
#[derive(Deserialize, PartialEq)]
struct Detailed {
    #[serde(flatten)]
    pull: PullRecord,
    changed_files: usize,
    merged: bool,
    additions: usize,
    deletions: usize,
}
impl PullRecord {
    pub(super) fn owned(&self, branch: &str) -> Result<Value, Error> {
        let summary = self.summary()?;
        if self.base.name != "main"
            || self.head.name != branch
            || self.head.repo != self.base.repo
            || self.user.as_ref().is_none_or(|u| {
                u.id != ACCOUNT_ID || u.login != homelab_versions::github::LOGIN
            })
        {
            return Err(invalid());
        }
        Ok(
            json!({"number":self.number,"url":summary["url"],"state":self.state,"draft":self.draft,"commit":self.head.sha,"base":self.base.sha}),
        )
    }
    pub(super) fn created(
        &self,
        branch: &str,
        head: &str,
        base: &str,
        title: &str,
        body: &str,
        draft: bool,
    ) -> Result<i32, Error> {
        self.owned(branch)?;
        if self.head.sha != head
            || self.base.sha != base
            || self.title != title
            || self.body.as_deref() != Some(body)
            || self.state != "open"
            || self.draft != draft
        {
            return Err(invalid());
        }
        self.number.try_into().map_err(|_| invalid())
    }
    fn summary(&self) -> Result<Value, Error> {
        if self
            .base
            .repo
            .as_ref()
            .is_none_or(|r| r.id != REPO_ID || r.full_name != REPOSITORY)
            || !(1..=9_007_199_254_740_991).contains(&self.number)
            || self.html_url
                != format!("https://github.com/{REPOSITORY}/pull/{}", self.number)
            || !matches!(self.state.as_str(), "open" | "closed")
            || self.title.encode_utf16().count() > 256
            || self
                .body
                .as_ref()
                .is_some_and(|s| s.encode_utf16().count() > 65_536)
            || [&self.head, &self.base]
                .iter()
                .any(|b| !commit_id(&b.sha) || b.name.encode_utf16().count() > 240)
        {
            return Err(invalid());
        }
        Ok(
            json!({"number":self.number,"url":self.html_url,"title":self.title,"state":self.state,"draft":self.draft,
            "author":self.user.as_ref().map(|u|&u.login),"head":{"commit":self.head.sha,"branch":self.head.name,"repository":self.head.repo.as_ref().map(|r|&r.full_name)},
            "base":{"commit":self.base.sha,"branch":self.base.name},"updatedAt":self.updated_at}),
        )
    }
}
#[derive(Deserialize)]
struct File {
    filename: String,
    previous_filename: Option<String>,
    status: String,
    additions: usize,
    deletions: usize,
    patch: Option<String>,
}

impl Reader<'_> {
    pub(super) async fn work(&self, q: Page) -> Result<Value, Error> {
        let page = q.page;
        if !(1..=40).contains(&page) {
            return Err(Error::bad("Choose a pull request page from 1 to 40."));
        }
        let commit = self.main_revision().await?;
        let pulls:Vec<PullRecord>=self.repository(&format!("/pulls?state=open&sort=created&direction=desc&per_page=25&page={page}"),4<<20).await?;
        let mut ids = HashSet::new();
        if pulls.len() > 25
            || pulls
                .iter()
                .any(|p| p.state != "open" || !ids.insert(p.number))
        {
            return Err(invalid());
        }
        let rows = pulls
            .iter()
            .map(PullRecord::summary)
            .collect::<Result<Vec<_>, _>>()?;
        self.require_main(&commit).await?;
        Ok(
            json!({"repository":REPOSITORY,"commit":commit,"page":page,"rows":rows,"nextPage":(rows.len()==25 && page<40).then_some(page+1),
            "truncated":rows.len()==25 && page==40,"complete":page==1 && rows.len()<25,"consistency":"best_effort"}),
        )
    }
    pub(super) async fn pull(&self, q: Pull) -> Result<Value, Error> {
        let page = q.page;
        if !(1..=9_007_199_254_740_991).contains(&q.number) || !(1..=10).contains(&page) {
            return Err(Error::bad(
                "Choose a valid pull request number and a page from 1 to 10.",
            ));
        }
        let (before, files) = self.pull_files(q.number, page).await?;
        let mut data = before.pull.summary()?;
        let expected = before
            .changed_files
            .saturating_sub((page as usize - 1) * 30)
            .min(30);
        let body = before.pull.body.as_deref().unwrap_or("");
        let (excerpt, truncated) = crate::mira::text_page::Page::prefix(body, 8000);
        data["body"] = json!(excerpt);
        data["bodyTruncated"] = json!(truncated);
        data["totalFiles"] = json!(before.changed_files);
        data["page"] = json!(page);
        data["nextPage"] = json!(
            (page as usize * 30 < before.changed_files && files.len() == 30 && page < 10)
                .then_some(page + 1)
        );
        data["truncated"] = json!(before.changed_files > 300 || files.len() < expected);
        data["files"]=json!(files.into_iter().map(|f|json!({"path":f.filename,"previousPath":f.previous_filename,"status":f.status})).collect::<Vec<_>>());
        Ok(data)
    }

    async fn pull_files(
        &self,
        number: u64,
        page: u32,
    ) -> Result<(Detailed, Vec<File>), Error> {
        if !(1..=9_007_199_254_740_991).contains(&number) || !(1..=100).contains(&page) {
            return Err(invalid());
        }
        let route = format!("/pulls/{}", number);
        let before: Detailed = self.repository(&route, 4 << 20).await?;
        if before.pull.number != number {
            return Err(invalid());
        }
        before.pull.summary()?;
        let files: Vec<File> = self
            .repository(&format!("{route}/files?per_page=30&page={page}"), 4 << 20)
            .await?;
        let expected = before
            .changed_files
            .saturating_sub((page as usize - 1) * 30)
            .min(30);
        let mut names = HashSet::new();
        if files.len() > expected
            || files.iter().any(|f| {
                !names.insert(&f.filename)
                    || f.filename.len() > 4096
                    || f.previous_filename.as_ref().is_some_and(|n| n.len() > 4096)
                    || !matches!(
                        f.status.as_str(),
                        "added"
                            | "removed"
                            | "modified"
                            | "renamed"
                            | "copied"
                            | "changed"
                            | "unchanged"
                    )
            })
        {
            return Err(invalid());
        }
        let after: Detailed = self.repository(&route, 4 << 20).await?;
        if before != after {
            return Err(Error::conflict("The pull request changed. Read it again."));
        }

        Ok((before, files))
    }
}
// The operator can request only a linked PR by number. A page is a snapshot
// of the exact head and base, not a statement about what a local job checked.
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::mira) struct PullPage {
    number: i32,
    title: String,
    state: String,
    draft: bool,
    merged: bool,
    head: String,
    base: String,
    head_branch: String,
    base_branch: String,
    additions: usize,
    deletions: usize,
    total_files: usize,
    page: u32,
    next_page: Option<u32>,
    truncated: bool,
    files: Vec<Changed>,
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Changed {
    path: String,
    previous_path: Option<String>,
    status: String,
    additions: usize,
    deletions: usize,
    patch: Option<String>,
}

impl PullPage {
    fn from_files(detail: Detailed, page: u32, files: Vec<File>) -> Result<Self, Error> {
        let pull = detail.pull;
        let total = detail.changed_files;
        let mut room = 384 * 1024;
        let count = files.len();
        let mut rows = Vec::with_capacity(count);
        for file in files {
            // Preserve file names and line counts even when GitHub omits a
            // binary patch, or displaying a complete hunk would exceed the page.
            let patch = file
                .patch
                .filter(|s| !s.is_empty() && !s.contains('\0') && s.len() <= room);
            if let Some(text) = &patch {
                room -= text.len();
            }
            rows.push(Changed {
                path: file.filename,
                previous_path: file.previous_filename,
                status: file.status,
                additions: file.additions,
                deletions: file.deletions,
                patch,
            });
        }
        let more = page as usize * 30 < total;
        let expected = total.saturating_sub((page as usize - 1) * 30).min(30);
        Ok(Self {
            number: pull.number.try_into().map_err(|_| invalid())?,
            title: pull.title,
            state: pull.state,
            draft: pull.draft,
            merged: detail.merged,
            head: pull.head.sha,
            base: pull.base.sha,
            head_branch: pull.head.name,
            base_branch: pull.base.name,
            additions: detail.additions,
            deletions: detail.deletions,
            total_files: total,
            page,
            next_page: (more && page < 100 && count == 30).then_some(page + 1),
            truncated: total > 3000 || count < expected,
            files: rows,
        })
    }
}

impl Provider {
    /// Serve an explicit read through the same checked account as the
    /// repository tools. Claiming a read cannot enqueue a publication.
    pub(in crate::mira) async fn serve_read(
        &'static self,
        pool: &PgPool,
    ) -> Result<(), Error> {
        let Some((id,number,page,version))=sqlx::query_as::<_,(Uuid,Option<i32>,Option<i32>,i32)>(
            "UPDATE mira_git_reads SET started_at=clock_timestamp() WHERE id=(
             SELECT id FROM mira_git_reads WHERE owner=$1 AND binding_hash=$2 AND started_at IS NULL
             AND created_at>clock_timestamp()-interval '40 seconds' AND created_at<=clock_timestamp()
             ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id,number,page,control_version")
            .bind(&self.owner).bind(self.binding).fetch_optional(pool).await? else{return Ok(())};
        let client = Reader {
            pool,
            provider: self,
            version,
            scope: Scope::OperatorRead(id),
        };
        let observe = async {
            client.confirm().await?;
            client.verify().await?;
            let value = match (number, page) {
                (Some(number), Some(page)) if number > 0 && (1..=100).contains(&page) => {
                    let (info, files) =
                        client.pull_files(number as u64, page as u32).await?;
                    serde_json::to_value(PullPage::from_files(info, page as u32, files)?)?
                }
                (None, None) => {
                    // Use the real read endpoints, discarding all repository data.
                    client.main_revision().await?;
                    let pulls: Vec<PullRecord> = client
                        .repository("/pulls?state=open&per_page=1", 1 << 20)
                        .await?;
                    if pulls.len() > 1 || pulls.iter().any(|pull| pull.state != "open") {
                        return Err(invalid());
                    }
                    Value::Bool(true)
                }
                _ => return Err(invalid()),
            };
            client.confirm().await?;
            if serde_json::to_vec(&value)?.len() > 900_000 {
                return Err(invalid());
            }
            Ok::<_, Error>(value)
        };
        let result = tokio::time::timeout(Duration::from_secs(30), observe)
            .await
            .ok()
            .and_then(Result::ok);
        sqlx::query("UPDATE mira_git_reads SET result=$2,finished_at=clock_timestamp() WHERE id=$1 AND owner=$3
            AND binding_hash=$4 AND control_version=$5 AND finished_at IS NULL AND created_at>now()-interval '75 seconds'")
            .bind(id).bind(result).bind(&self.owner).bind(self.binding).bind(version).execute(pool).await?;
        Ok(())
    }
}
