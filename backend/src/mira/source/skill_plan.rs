use super::{
    Selected, Tx, available, changed, dependencies,
    json_edit::{self, Document},
    key, numeric, release, source_lock,
};
use crate::{
    Error,
    mira::{authority::RunPrincipal, files, skills},
};
use homelab_workspace::{FileEdit, Plan, commit_id};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use sqlx::PgPool;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;

use crate::mira::git::REPOSITORY;
const MANIFEST: &str = "package.json";
const BUNDLE: &str = "apps/mira/src/server/skills/packages.json";
const TRUSTED: &str = include_str!("../../../../package.json");

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(in crate::mira) struct Request {
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
    #[schemars(length(min = 1))]
    skills: Vec<Choice>,
    edits_id: Option<Uuid>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Choice {
    skill: String,
    pinned: String,
    version: String,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReleaseSummary {
    skill: String,
    tag: String,
    revision: String,
    content_hash: String,
    files: usize,
}

#[derive(serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Output {
    edits_id: Uuid,
    releases: Vec<ReleaseSummary>,
}

pub(super) fn output_schema() -> Value {
    crate::mcp::serialized_schema::<Output>()
}

impl Request {
    pub(in crate::mira) async fn authorize(
        &self,
        tx: &mut Tx<'_>,
        run: &RunPrincipal,
    ) -> Result<(), Error> {
        if !commit_id(&self.commit) || self.skills.is_empty() {
            return Err(Error::bad(
                "Choose a full commit and at least one skill update.",
            ));
        }
        let count = self
            .skills
            .iter()
            .map(|choice| &choice.skill)
            .collect::<HashSet<_>>()
            .len();
        let trusted = pins(TRUSTED)?;
        if count != self.skills.len()
            || self.skills.iter().any(|choice| {
                !trusted.contains_key(&choice.skill)
                    || numeric(&choice.pinned)
                        .zip(numeric(&choice.version))
                        .is_none_or(|(old, new)| new <= old)
            })
        {
            return Err(Error::bad(
                "Choose each registered skill once with a newer numeric version.",
            ));
        }
        source_lock(tx).await?;
        let fresh = dependencies::snapshot(&mut **tx)
            .await?
            .filter(|s| s.fresh)
            .ok_or_else(changed)?;
        let offered: Vec<_> = fresh.value.items.iter().filter_map(available).collect();
        let task=sqlx::query_scalar::<_,Option<Uuid>>("SELECT task_id FROM mira_runs WHERE id=$1 AND owner=$2 AND conversation_id=$3 AND lease_token=$4 AND lease_expires_at>clock_timestamp() AND state='running' AND NOT cancel_requested")
            .bind(run.id()).bind(run.owner()).bind(run.chat()).bind(run.lease()).fetch_optional(&mut **tx).await?.ok_or_else(changed)?;
        let mut allowed = offered.as_slice();
        let scoped: Vec<Selected>;
        if let Some(task) = task {
            let (stored,choices)=sqlx::query_as::<_,(Option<Uuid>,Option<Value>)>("SELECT preparation_key, preparation_updates FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR SHARE")
                .bind(task).bind(run.owner()).fetch_optional(&mut **tx).await?.ok_or_else(changed)?;
            if let Some(expected) =
                stored.or_else(|| (task.get_version_num() == 8).then_some(task))
            {
                let selected: Vec<Selected> = choices
                    .map(serde_json::from_value)
                    .transpose()?
                    .unwrap_or_default();
                scoped = offered
                    .iter()
                    .filter(|r| {
                        selected
                            .iter()
                            .any(|s| s.pin.dependency == r.pin.dependency)
                    })
                    .cloned()
                    .collect();
                if key(run.owner(), REPOSITORY, &scoped)? == expected {
                    allowed = &scoped;
                } else if key(run.owner(), REPOSITORY, &offered)? != expected {
                    let one = offered
                        .iter()
                        .find(|r| {
                            key(run.owner(), REPOSITORY, std::slice::from_ref(r)).ok()
                                == Some(expected)
                        })
                        .ok_or_else(changed)?;
                    allowed = std::slice::from_ref(one);
                }
            }
        }
        if self.skills.iter().any(|c| {
            !allowed.iter().any(|r| {
                r.pin.dependency.strip_prefix("skills:") == Some(&c.skill)
                    && r.pin.pinned == c.pinned
                    && r.pin.available == c.version
            })
        }) {
            return Err(changed());
        }
        Ok(())
    }

    pub(in crate::mira) async fn prepare(
        &self,
        pool: &PgPool,
        run: &RunPrincipal,
    ) -> Result<(Vec<u8>, Value), Error> {
        {
            let mut tx = pool.begin().await?;
            self.authorize(&mut tx, run).await?;
            tx.commit().await?;
        }
        let initial = if let Some(id) = self.edits_id {
            let (_, bytes) =
                files::attached_file(pool, run.owner(), run.chat(), id).await?;
            Plan::parse(&bytes, &self.commit)
                .map_err(Error::bad)?
                .into_files()
        } else {
            vec![]
        };
        if initial.iter().any(|file| file.path() == BUNDLE) {
            return Err(Error::bad(
                "The existing plan already changes the skill bundle.",
            ));
        }
        let (manifest, bundle) = tokio::try_join!(
            release::raw(REPOSITORY, &self.commit, MANIFEST, 262_144),
            release::raw(REPOSITORY, &self.commit, BUNDLE, 16 << 20)
        )?;
        let utf8 = |b| {
            std::str::from_utf8(b)
                .map_err(|_| Error::bad("The source document is not valid UTF-8."))
        };
        self.compile(utf8(&manifest)?, utf8(&bundle)?, initial)
            .await
    }

    async fn compile(
        &self,
        manifest: &str,
        bundle: &str,
        mut files: Vec<FileEdit>,
    ) -> Result<(Vec<u8>, Value), Error> {
        let combined = if let Some(i) = files.iter().position(|f| f.path() == MANIFEST) {
            files
                .remove(i)
                .resolve(Some(manifest))
                .map_err(Error::bad)?
                .ok_or_else(|| Error::bad("The existing plan deletes the manifest."))?
        } else {
            manifest.to_owned()
        };
        let old = skill_members(manifest)?;
        let new = skill_members(&combined)?;
        if serde_json::from_str::<Value>(old)? != serde_json::from_str::<Value>(new)? {
            return Err(Error::bad("The existing plan already changes skill pins."));
        }
        skills::verify_candidate(manifest, bundle)?;
        let trusted = pins(TRUSTED)?;
        let installed = pins(manifest)?;
        let manifest_skills = json_edit::members(new)?;
        let mut packages = BTreeMap::new();
        for package in serde_json::from_str::<Vec<&RawValue>>(bundle)? {
            let fields = json_edit::members(package.get())?;
            let id: String = serde_json::from_str(required(&fields, "id")?.get())?;
            packages.insert(id, fields);
        }
        let mut manifest_edit = Document::new(&combined);
        let mut bundle_edit = Document::new(bundle);
        let mut releases = vec![];
        for choice in &self.skills {
            let id = &choice.skill;
            let pin = installed.get(id).ok_or_else(changed)?;
            let allowed = trusted.get(id).ok_or_else(changed)?;
            if pin.version != choice.pinned
                || pin.entrypoint != allowed.entrypoint
                || pin.include != allowed.include
                || pin.update != allowed.update
            {
                return Err(changed());
            }
            let record = json_edit::members(required(&manifest_skills, id)?.get())?;
            let entry = packages.get(id).ok_or_else(changed)?;
            if serde_json::from_str::<String>(required(entry, "revision")?.get())?
                != pin.revision
            {
                return Err(changed());
            }
            let new = release::read(allowed, &choice.version).await?;
            for (field, value) in
                [("version", &choice.version), ("revision", &new.revision)]
            {
                manifest_edit.set(required(&record, field)?, value)?;
                bundle_edit.set(required(entry, field)?, value)?;
            }
            manifest_edit.set(required(&record, "contentHash")?, &new.content_hash)?;
            bundle_edit.set(
                required(entry, "sources")?,
                &[format!(
                    "https://github.com/{}/tree/{}",
                    allowed.update.repository, new.revision
                )],
            )?;
            bundle_edit.set(required(entry, "files")?, &new.files)?;
            releases.push(ReleaseSummary {
                skill: id.clone(),
                tag: new.tag,
                revision: new.revision,
                content_hash: new.content_hash,
                files: new.files.len(),
            });
        }
        let new_manifest = manifest_edit.finish()?;
        let new_bundle = bundle_edit.finish()?;
        skills::verify_candidate(&new_manifest, &new_bundle)?;
        for (path, before, after) in [
            (MANIFEST, manifest, new_manifest.as_str()),
            (BUNDLE, bundle, new_bundle.as_str()),
        ] {
            let edit = FileEdit::between(path.into(), Some(before), Some(after));
            if edit.resolve(Some(before)).map_err(Error::bad)?.as_deref() != Some(after) {
                return Err(Error::bad(
                    "The checked documents could not be reproduced from the edit plan.",
                ));
            }
            files.push(edit);
        }
        Ok((
            Plan::document(&self.commit, files).map_err(Error::bad)?,
            json!({"releases":releases}),
        ))
    }
}

fn skill_members(manifest: &str) -> Result<&str, Error> {
    json_edit::member(json_edit::member(manifest, "config")?, "skills")
}
fn pins(manifest: &str) -> Result<BTreeMap<String, release::Pin>, Error> {
    Ok(serde_json::from_str(skill_members(manifest)?)?)
}
fn required<'a>(
    fields: &BTreeMap<String, &'a RawValue>,
    key: &str,
) -> Result<&'a RawValue, Error> {
    fields.get(key).copied().ok_or_else(changed)
}
