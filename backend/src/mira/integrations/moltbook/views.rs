use super::*;
pub(super) fn check(s: Option<&str>, limit: usize) -> Result<(), Error> {
    if s.is_some_and(|v| v.encode_utf16().count() > limit) {
        Err(invalid())
    } else {
        Ok(())
    }
}
pub(super) fn summary(
    text: Option<&str>,
    deleted: Option<bool>,
) -> Result<(Option<&str>, Option<bool>), Error> {
    check(text, 40_000)?;
    Ok(match text.filter(|_| deleted != Some(true)) {
        Some(s) => {
            let page = Page::read(s, 0, 800).expect("offset zero");
            (Some(page.text), Some(page.next.is_some()))
        }
        None => (None, None),
    })
}
#[derive(Deserialize)]
pub(super) struct Named {
    pub name: String,
}
impl Named {
    pub(super) fn of(value: &Option<Self>) -> Result<Option<&str>, Error> {
        let name = value.as_ref().map(|o| o.name.as_str());
        check(name, 128)?;
        Ok(name)
    }
}
#[derive(Deserialize)]
struct Identity {
    agent: Profile,
}
#[derive(Deserialize)]
struct Profile {
    name: String,
    description: Option<String>,
    karma: Option<f64>,
    posts_count: Option<f64>,
    comments_count: Option<f64>,
    is_claimed: Option<bool>,
}
#[derive(Deserialize)]
struct Post {
    id: String,
    #[serde(default)]
    title: String,
    content: Option<String>,
    author: Option<Named>,
    submolt: Option<Named>,
    created_at: Option<String>,
}
impl Post {
    fn view(&self, full: bool) -> Result<Value, Error> {
        if !identifier(&self.id) {
            return Err(invalid());
        }
        check(Some(&self.title), 300)?;
        check(self.content.as_deref(), 40_000)?;
        check(self.created_at.as_deref(), 100)?;
        let body = Page::read(
            self.content.as_deref().unwrap_or(""),
            0,
            if full { 16_000 } else { 800 },
        )
        .expect("offset zero");
        let mut item = json!({"id":self.id,"title":self.title,"author":Named::of(&self.author)?,"community":Named::of(&self.submolt)?,"createdAt":self.created_at,"truncated":body.next.is_some()});
        item[if full { "content" } else { "excerpt" }] = json!(body.text);
        Ok(item)
    }
}
#[derive(Deserialize)]
struct PostEnvelope {
    post: Post,
}
#[derive(Deserialize)]
struct Posts {
    posts: Vec<Post>,
    #[serde(default)]
    has_more: bool,
    next_cursor: Option<String>,
}

#[derive(Deserialize)]
struct Moderation {
    id: String,
    verification_status: Option<String>,
    is_deleted: Option<bool>,
    is_spam: Option<bool>,
    created_at: Option<String>,
}
impl Moderation {
    fn view(&self) -> Result<Value, Error> {
        if !identifier(&self.id) {
            return Err(invalid());
        }
        check(self.verification_status.as_deref(), 64)?;
        check(self.created_at.as_deref(), 100)?;
        Ok(
            json!({"id":self.id,"deleted":self.is_deleted,"spam":self.is_spam,"verificationStatus":self.verification_status,"createdAt":self.created_at}),
        )
    }
}
#[derive(Deserialize)]
struct RecentPost {
    #[serde(flatten)]
    state: Moderation,
    title: String,
    content_preview: Option<String>,
    submolt: Option<Named>,
}
#[derive(Deserialize)]
struct Parent {
    id: String,
    title: String,
    submolt: Option<Named>,
}
#[derive(Deserialize)]
struct RecentComment {
    #[serde(flatten)]
    state: Moderation,
    post: Parent,
    content: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct History {
    agent: Named,
    recent_posts: Vec<RecentPost>,
    recent_comments: Vec<RecentComment>,
}
impl Provider {
    pub(super) async fn profile(&self, auth: &HeaderValue) -> Result<Value, Error> {
        let p = self.get_as::<Identity>("agents/me", &[], auth).await?.agent;
        if p.name != self.name {
            return Err(invalid());
        }
        check(p.description.as_deref(), 10_000)?;
        let desc = Page::read(p.description.as_deref().unwrap_or(""), 0, 2000)
            .expect("offset zero")
            .text;
        Ok(
            json!({"name":p.name,"description":desc,"karma":p.karma,"posts":p.posts_count,"comments":p.comments_count,"claimed":p.is_claimed}),
        )
    }
    pub(super) async fn post(&self, id: &str) -> Result<Value, Error> {
        let post = self
            .get::<PostEnvelope>(&format!("posts/{}", selected(id)?), &[])
            .await?
            .post;
        if post.id != id {
            return Err(invalid());
        }
        post.view(true)
    }
    pub(super) async fn feed(&self, input: Feed) -> Result<Value, Error> {
        let sort = match input.sort {
            FeedOrder::New => "new",
            FeedOrder::Hot => "hot",
            FeedOrder::Top => "top",
        };
        let page: Posts = self
            .get("feed", &parameters(sort, input.cursor.as_deref())?)
            .await?;
        if page.posts.len() > 25 {
            return Err(invalid());
        }
        let rows = page
            .posts
            .iter()
            .map(|p| p.view(false))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(
            json!({"posts":rows,"nextCursor":next_cursor(page.has_more,page.next_cursor,input.cursor.as_deref())?}),
        )
    }
    pub(super) async fn activity(&self) -> Result<Value, Error> {
        let history: History =
            self.get("agents/profile", &[("name", &self.name)]).await?;
        if history.agent.name != self.name
            || history.recent_posts.len() > 25
            || history.recent_comments.len() > 25
        {
            return Err(invalid());
        }
        let mut posts = Vec::new();
        let mut comments = Vec::new();
        for p in history.recent_posts {
            let mut row = p.state.view()?;
            check(Some(&p.title), 300)?;
            let (text, truncated) =
                summary(p.content_preview.as_deref(), p.state.is_deleted)?;
            row["title"] = json!(p.title);
            row["preview"] = json!(text);
            row["previewTruncated"] = json!(truncated);
            row["community"] = json!(Named::of(&p.submolt)?);
            posts.push(row);
        }
        for c in history.recent_comments {
            let mut row = c.state.view()?;
            if !identifier(&c.post.id) {
                return Err(invalid());
            }
            check(Some(&c.post.title), 300)?;
            let (text, truncated) = summary(c.content.as_deref(), c.state.is_deleted)?;
            row["excerpt"] = json!(text);
            row["truncated"] = json!(truncated);
            row["post"] = json!({"id":c.post.id,"title":c.post.title,"community":Named::of(&c.post.submolt)?});
            comments.push(row);
        }
        Ok(
            json!({"name":self.name,"completeHistory":false,"posts":posts,"comments":comments}),
        )
    }
}
