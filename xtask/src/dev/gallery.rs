//! Serve only the local component examples. No database, site configuration or API.
use super::{Result, interruptible};
use axum::{Router, body::Bytes, http::header, routing::get};
use serde_json::json;
use std::{fs, net::Ipv4Addr};
use tokio::net::TcpListener;

const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
    img-src 'self' data:; frame-src 'self'; frame-ancestors 'self'; form-action 'none'; base-uri 'none'";

pub(crate) fn run() -> Result<()> {
    crate::check_bun()?;
    let output = tempfile::tempdir()?;
    crate::web::compile(
        "desktop",
        output.path(),
        json!({"preview": "./xtask/preview/main.tsx"}),
        json!({}),
    )?;

    let mut app = Router::new();
    for (route, name, mime) in [
        ("/preview.js", "preview.js", "text/javascript"),
        ("/preview.css", "preview.css", "text/css"),
    ] {
        let data = Bytes::from(fs::read(output.path().join(name))?);
        app = app.route(
            route,
            get(move || async move { ([(header::CONTENT_TYPE, mime)], data) }),
        );
    }
    let app = app.route(
        "/",
        get(|| async {
            (
                [(header::CONTENT_SECURITY_POLICY, POLICY)],
                axum::response::Html(include_str!("../../preview/index.html")),
            )
        }),
    );
    drop(output);
    interruptible(async move {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        println!("Component preview at http://{}/", listener.local_addr()?);
        axum::serve(listener, app).await?;
        Ok(())
    })
}
