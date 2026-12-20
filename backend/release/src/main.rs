//! Publish the already-qualified artifacts of one GitHub release.
mod computer;
mod images;
#[path = "../../versions/src/product.rs"]
pub mod product;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    env,
    error::Error,
    ffi::OsStr,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

struct Release {
    tag: String,
    version: String,
    revision: String,
    prerelease: bool,
}
impl Release {
    fn environment() -> Result<Self> {
        let tag = env::var("RELEASE_TAG")?;
        let revision = env::var("SOURCE_SHA")?;
        let version = tag.strip_prefix('v').ok_or("Invalid release tag.")?;
        let parsed = product::parse(version).ok_or("Invalid product version.")?;
        let prerelease = parsed.build != product::STABLE;
        if version != env!("CARGO_PKG_VERSION")
            || env::var("RELEASE_PRERELEASE")? != prerelease.to_string()
            || !hex(&revision, 40)
        {
            return Err("Invalid release identity.".into());
        }
        Ok(Self {
            version: version.into(),
            tag,
            revision,
            prerelease,
        })
    }
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
fn hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn arg(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| "Invalid release asset path.".into())
}
fn json(bytes: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice(bytes)?)
}
fn sum(reader: impl Read) -> io::Result<String> {
    let mut h = Sha256::new();
    use io::BufRead;
    let mut buf = io::BufReader::with_capacity(64 * 1024, reader);
    loop {
        let bytes = buf.fill_buf()?;
        if bytes.is_empty() {
            break;
        }
        h.update(bytes);
        let count = bytes.len();
        buf.consume(count);
    }
    Ok(hex::encode(h.finalize()))
}
fn file_size(p: &Path) -> Result<u64> {
    let max = if p.extension() == Some(OsStr::new("zip")) {
        1024
    } else {
        512
    } * 1024
        * 1024;
    let meta = fs::symlink_metadata(p)?;
    if !meta.is_file() || !(1..=max).contains(&meta.len()) {
        return Err("Invalid release asset.".into());
    }
    Ok(meta.len())
}
fn file_digest(p: &Path) -> Result<(u64, String)> {
    Ok((file_size(p)?, sum(fs::File::open(p)?)?))
}
async fn output(program: &str, args: &[&str]) -> Result<std::process::Output> {
    let child = Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .output();
    Ok(tokio::time::timeout(Duration::from_secs(60), child).await??)
}
async fn read_json(program: &str, args: &[&str]) -> Result<Value> {
    let executed = output(program, args).await?;
    if !executed.status.success() {
        return Err(format!("{program} {} failed.", args[0]).into());
    }
    json(&executed.stdout)
}
async fn run(program: &str, args: &[&str]) -> Result<()> {
    let status = Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .status()
        .await?;
    if !status.success() {
        return Err(format!("{program} {} failed.", args[0]).into());
    }
    Ok(())
}
async fn publication(r: &Release) -> Result<Value> {
    let record = read_json(
        "gh",
        &[
            "release",
            "view",
            &r.tag,
            "--json",
            "tagName,isDraft,isPrerelease,assets",
        ],
    )
    .await?;
    if record["tagName"] != r.tag
        || record["isDraft"] != false
        || record["isPrerelease"] != r.prerelease
    {
        return Err(
            "Published release does not match the tag and release channel.".into(),
        );
    }
    Ok(record)
}
async fn publish_assets(r: &Release, assets: &[PathBuf]) -> Result<()> {
    let record = publication(r).await?;
    let existing = record["assets"]
        .as_array()
        .ok_or("Invalid release assets.")?
        .iter()
        .map(|x| x["name"].as_str().ok_or("Missing release asset name."))
        .collect::<std::result::Result<HashSet<_>, _>>()?;
    let tmp = tempfile::tempdir()?;
    let mut missing = Vec::new();
    for path in assets {
        let name = path
            .file_name()
            .and_then(OsStr::to_str)
            .ok_or("Invalid asset name.")?;
        if existing.contains(name) {
            run(
                "gh",
                &[
                    "release",
                    "download",
                    &r.tag,
                    "--pattern",
                    name,
                    "--dir",
                    arg(tmp.path())?,
                ],
            )
            .await?;
            if file_digest(&tmp.path().join(name))? != file_digest(path)? {
                return Err("Existing release asset differs.".into());
            }
        } else {
            file_size(path)?;
            missing.push(arg(path)?)
        }
    }
    if !missing.is_empty() {
        let mut args = vec!["release", "upload", &r.tag];
        args.extend(missing);
        run("gh", &args).await?;
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let result = async {
        let r = Release::environment()?;
        match env::args().skip(1).collect::<Vec<_>>().as_slice() {
            [op] if op == "images" => images::publish(&r).await,
            [op] if op == "computer" => {
                computer::publish(
                    &r,
                    Path::new(
                        &env::var_os("COMPUTER_RELEASE_DIRECTORY")
                            .ok_or("Missing Windows release directory.")?,
                    ),
                )
                .await
            }
            [op, arch, dir]
                if op == "linux-host" && matches!(arch.as_str(), "amd64" | "arm64") =>
            {
                let asset = Path::new(dir)
                    .join(format!("homelab-host-{}-linux-{arch}.tar.gz", r.version));
                publish_assets(&r, &[asset]).await
            }
            _ => Err("Choose images, computer or linux-host ARCH DIRECTORY.".into()),
        }
    }
    .await;
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Release publication stopped: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
