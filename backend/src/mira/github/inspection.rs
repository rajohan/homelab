use super::*;

pub(super) fn branch(id: Uuid) -> String {
    format!("mira/publication/{id}")
}
impl Reader<'_> {
    pub(super) async fn branch_head(
        &self,
        branch: &str,
    ) -> Result<Option<String>, Error> {
        let response = self
            .fetch(&format!("{REPO_PATH}/git/ref/heads/{branch}"))
            .await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let reference: git::Ref = http::decode(response, 16_384).await?;
        if reference.name != format!("refs/heads/{branch}")
            || reference.object.kind != "commit"
            || !commit_id(&reference.object.sha)
        {
            return Err(invalid());
        }
        Ok(Some(reference.object.sha))
    }

    pub(super) async fn observe(&self, id: Uuid) -> Result<Value, Error> {
        self.verify().await?;
        let branch = branch(id);
        let head = self.branch_head(&branch).await?;
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("state", "all")
            .append_pair("head", &format!("rajohan:{branch}"))
            .append_pair("base", "main")
            .append_pair("per_page", "2")
            .finish();
        let pulls: Vec<pulls::PullRecord> =
            self.repository(&format!("/pulls?{query}"), 4 << 20).await?;
        if pulls.len() > 1 {
            return Err(invalid());
        }
        let pr = pulls.first().map(|p| p.owned(&branch)).transpose()?;
        Ok(json!({"branchSha":head,"pullRequest":pr}))
    }
}
impl Provider {
    /// An operator-requested observation can refresh a receipt but never reopen the write queue.
    pub(in crate::mira) async fn inspect(
        &'static self,
        pool: &PgPool,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        if !super::super::automations::try_controls(&mut tx, &self.owner).await? {
            return Ok(());
        }
        let Some(version) =
            integrations::send_permission(&mut tx, &self.owner, "github", self.binding)
                .await?
        else {
            return Ok(());
        };
        let token = Uuid::now_v7();
        let id=sqlx::query_scalar::<_,Uuid>("UPDATE mira_code_publications SET inspection_token=$3,inspection_started_at=clock_timestamp()
            WHERE id=(SELECT id FROM mira_code_publications WHERE owner=$1 AND binding_hash=$2 AND inspection_requested AND state IN ('published','needs_attention')
            AND (inspection_token IS NULL OR inspection_started_at<clock_timestamp()-interval '90 seconds') ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) RETURNING id")
            .bind(&self.owner).bind(self.binding).bind(token).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        let Some(id) = id else {
            return Ok(());
        };
        let reader = Reader {
            pool,
            provider: self,
            scope: Scope::Inspection { id, token },
            version,
        };
        let observed = tokio::time::timeout(Duration::from_secs(60), reader.observe(id))
            .await
            .ok()
            .and_then(Result::ok);
        let mut tx = pool.begin().await?;
        super::super::automations::controls(&mut tx, &self.owner).await?;
        let current =
            integrations::send_permission(&mut tx, &self.owner, "github", self.binding)
                .await?;
        let observed = observed.filter(|_| current == Some(version));
        let message = if observed.is_some() {
            "GitHub status inspected. This observation does not retry or approve publication."
        } else {
            "GitHub inspection could not be completed. You can request another read-only inspection."
        };
        sqlx::query("UPDATE mira_code_publications SET observation=coalesce($4,observation),observed_at=CASE WHEN $4::jsonb IS NULL THEN observed_at ELSE clock_timestamp() END,
            inspection_requested=false,inspection_token=NULL,message=$5,version=version+1,updated_at=now()
            WHERE id=$1 AND owner=$2 AND inspection_token=$3 AND binding_hash=$6 AND inspection_requested AND state IN ('published','needs_attention')")
            .bind(id).bind(&self.owner).bind(token).bind(observed).bind(message).bind(self.binding).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
}
