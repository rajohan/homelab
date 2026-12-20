//! Compare Release Please versions without building the workspace.
#[path = "../../../backend/versions/src/product.rs"]
pub mod product;

use std::process::ExitCode;

fn main() -> ExitCode {
    let version = |key| std::env::var(key).ok().and_then(|s| product::parse(&s));
    match (version("OLD"), version("NEW")) {
        (Some(old), Some(new)) if old < new => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}
