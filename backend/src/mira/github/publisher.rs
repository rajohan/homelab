use super::*;
use crate::mira::integration_records::code::Proposal;
use homelab_workspace::Plan;
use outbox::{Attempt, Observed};
use std::collections::BTreeMap;

mod labels;
enum Step {
    Tree,
    Commit,
    Branch,
    PullRequest,
    Labels(i32),
}

#[derive(PartialEq)]
struct Object {
    kind: String,
    mode: String,
    sha: String,
}
impl From<&git::Entry> for Object {
    fn from(e: &git::Entry) -> Self {
        Self {
            kind: e.kind.clone(),
            mode: e.mode.clone(),
            sha: e.sha.clone(),
        }
    }
}
fn leaves(tree: &git::Tree) -> BTreeMap<String, Object> {
    tree.tree
        .iter()
        .filter(|e| e.kind != "tree")
        .map(|e| (e.path.clone(), Object::from(e)))
        .collect()
}
struct Prepared {
    parent: String,
    expected: BTreeMap<String, Object>,
    changes: Vec<Value>,
}
#[derive(Deserialize, PartialEq)]
struct Author {
    name: String,
    email: String,
    date: chrono::DateTime<chrono::Utc>,
}
#[derive(Deserialize)]
struct CreatedCommit {
    sha: String,
    tree: git::TreeId,
    parents: Vec<git::TreeId>,
    message: String,
    author: Author,
    committer: Author,
}
impl CreatedCommit {
    fn matches(
        &self,
        sha: &str,
        tree: &str,
        base: &str,
        title: &str,
        author: &Author,
    ) -> bool {
        self.sha == sha
            && self.tree.sha == tree
            && self.parents.len() == 1
            && self.parents[0].sha == base
            && self.message == title
            && &self.author == author
            && &self.committer == author
    }
}

impl Provider {
    pub(in crate::mira) async fn improvement_source(
        &'static self,
        pool: &PgPool,
        a: &improvements::coordinator::Attempt,
        commit: &str,
        plan: Option<Plan>,
    ) -> Result<(), Error> {
        if self.owner != a.owner {
            return Err(paused());
        }
        let reader = Reader {
            pool,
            provider: self,
            scope: Scope::Improvement(a),
            version: a.github_control,
        };
        reader.verify().await?;
        for page in 1..=40 {
            let work = reader.work(pulls::Page { page }).await?;
            if work["commit"] != commit {
                return Err(moved());
            }
            if work["rows"]
                .as_array()
                .ok_or_else(invalid)?
                .iter()
                .any(|r| r["author"] == homelab_versions::github::LOGIN)
            {
                return Err(Error::precondition("Another Mira pull request is open."));
            }
            if work["truncated"] == true {
                return Err(Error::precondition(
                    "The open pull request inventory is incomplete.",
                ));
            }
            if work["nextPage"].is_null() {
                break;
            }
        }
        if let Some(plan) = plan {
            reader
                .prepare(commit, plan, improvements::POLICY.maximum_file_bytes)
                .await?;
        }
        reader.require_main(commit).await?;
        reader.confirm().await
    }
}

impl Reader<'_> {
    async fn prepare(
        &self,
        commit: &str,
        plan: Plan,
        max_source_bytes: usize,
    ) -> Result<Prepared, Error> {
        let tree = self.base_tree(commit).await?;
        let mut expected = leaves(&tree);
        let by_path: BTreeMap<_, _> =
            tree.tree.iter().map(|e| (e.path.as_str(), e)).collect();
        let mut total = 0;
        let mut changes = Vec::new();
        for file in plan.into_files() {
            let path = file.path();
            if path
                .match_indices('/')
                .any(|(i, _)| by_path.get(&path[..i]).is_some_and(|e| e.kind != "tree"))
            {
                return Err(Error::conflict(
                    "A selected path traverses a non-directory entry.",
                ));
            }
            let (before, mode) = if let Some(e) = by_path.get(path) {
                let size=e.size.filter(|&n|e.regular() && n<=max_source_bytes).ok_or_else(||Error::conflict("The selected file is not a regular text source within the publication limit."))?;
                (Some(self.source_text(e, size).await?), e.mode.as_str())
            } else {
                (None, "100644")
            };
            let after = file.resolve(before.as_deref()).map_err(Error::conflict)?;
            total += before
                .as_ref()
                .map_or(0, String::len)
                .max(after.as_ref().map_or(0, String::len));
            if total > 32 << 20 {
                return Err(Error::bad(
                    "The selected sources exceed the publication limit.",
                ));
            }
            if let Some(content) = after {
                expected.insert(
                    path.to_owned(),
                    Object {
                        kind: "blob".into(),
                        mode: mode.to_owned(),
                        sha: git::blob_id(content.as_bytes()),
                    },
                );
                changes.push(
                    json!({"path":path,"mode":mode,"type":"blob","content":content}),
                );
            } else {
                expected.remove(path);
                changes.push(json!({"path":path,"mode":mode,"type":"blob","sha":null}));
            }
        }
        Ok(Prepared {
            parent: tree.sha,
            expected,
            changes,
        })
    }

    async fn post<T: DeserializeOwned>(
        &self,
        attempt: &Attempt,
        step: Step,
        body: Value,
    ) -> Result<T, Error> {
        let (phase, suffix) = match step {
            Step::Tree => ("tree", "/git/trees".to_owned()),
            Step::Commit => ("commit", "/git/commits".to_owned()),
            Step::Branch => ("branch", "/git/refs".to_owned()),
            Step::PullRequest => ("pull_request", "/pulls".to_owned()),
            Step::Labels(number) => ("labels", format!("/issues/{number}/labels")),
        };
        self.verify().await?;
        attempt.sending(self.pool, self.provider, phase).await?;
        self.confirm().await?;
        let response = self
            .request(reqwest::Method::POST, &format!("{REPO_PATH}{suffix}"))?
            .json(&body)
            .send()
            .await
            .map_err(|_| http::failed())?;
        http::decode(response, 4 << 20).await
    }

    pub(super) async fn publish(
        &self,
        a: &Attempt,
        q: Proposal,
        plan: Plan,
    ) -> Result<(), Error> {
        let p = self.provider;
        let branch = inspection::branch(a.id);
        let existing = self.observe(a.id).await?;
        if !existing["branchSha"].is_null() || !existing["pullRequest"].is_null() {
            return Err(Error::conflict(
                "This publication already exists. Inspect the existing attempt.",
            ));
        }
        let prepared = self.prepare(&q.commit, plan, 16 << 20).await?;
        self.verify().await?;
        let selection = self.publication_labels(&q.title, &prepared.changes).await?;
        self.require_main(&q.commit).await?;
        let tree: git::TreeId = self
            .post(
                a,
                Step::Tree,
                json!({"base_tree":prepared.parent,"tree":prepared.changes}),
            )
            .await?;
        let observed = self.tree_at(&tree.sha).await?;
        if leaves(&observed) != prepared.expected {
            return Err(invalid());
        }
        a.confirmed(self.pool, p, "tree", Observed::Tree(&tree.sha))
            .await?;
        let author = Author {
            name: "Mira".into(),
            email: "mira@ai.rajohan.no".into(),
            date: a.authored,
        };
        let actor = json!({"name":author.name,"email":author.email,"date":author.date});
        let commit:CreatedCommit=self.post(a,Step::Commit,json!({"message":q.title,"tree":tree.sha,"parents":[q.commit],"author":actor,"committer":actor})).await?;
        if !commit_id(&commit.sha)
            || !commit.matches(&commit.sha, &tree.sha, &q.commit, &q.title, &author)
        {
            return Err(invalid());
        }
        let stored: CreatedCommit = self
            .repository(&format!("/git/commits/{}", commit.sha), 4 << 20)
            .await?;
        if !stored.matches(&commit.sha, &tree.sha, &q.commit, &q.title, &author) {
            return Err(invalid());
        }
        a.confirmed(self.pool, p, "commit", Observed::Commit(&commit.sha))
            .await?;
        self.require_main(&q.commit).await?;
        if self.branch_head(&branch).await?.is_some() {
            return Err(Error::conflict("The branch already exists."));
        }
        let name = format!("refs/heads/{branch}");
        let reference: git::Ref = self
            .post(a, Step::Branch, json!({"ref":name,"sha":commit.sha}))
            .await?;
        if reference.name != name
            || reference.object.kind != "commit"
            || reference.object.sha != commit.sha
            || self.branch_head(&branch).await?.as_deref() != Some(&commit.sha)
        {
            return Err(invalid());
        }
        a.confirmed(self.pool, p, "branch", Observed::None).await?;
        self.require_main(&q.commit).await?;
        if self.branch_head(&branch).await?.as_deref() != Some(&commit.sha) {
            return Err(invalid());
        }
        let body = format!("{}\n\n<!-- homelab:mira:publication:{} -->", q.body, a.id);
        let pull:pulls::PullRecord=self.post(a,Step::PullRequest,json!({"title":q.title,"body":body,"head":branch,"base":"main","draft":a.draft,"maintainer_can_modify":false})).await?;
        let number =
            pull.created(&branch, &commit.sha, &q.commit, &q.title, &body, a.draft)?;
        // Record the PR before the independent label write so even an
        // interrupted attempt can be repaired on this PR without republishing.
        a.confirmed(self.pool, p, "pull_request", Observed::Pull(number))
            .await?;
        let applied: Vec<labels::Label> = self
            .post(a, Step::Labels(number), json!({"labels":selection}))
            .await?;
        if !labels::contains(&applied, &selection) {
            return Err(invalid());
        }
        let saved: labels::LabeledPull = self
            .repository(&format!("/pulls/{number}"), 4 << 20)
            .await?;
        if saved.record.created(
            &branch,
            &commit.sha,
            &q.commit,
            &q.title,
            &body,
            a.draft,
        )? != number
            || !labels::contains(&saved.labels, &selection)
        {
            return Err(invalid());
        }
        a.confirmed(self.pool, p, "labels", Observed::None).await
    }
}
