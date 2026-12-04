use super::Result;
use homelab_workspace::retained::{Store, key};
use std::{
    io::{self, Read, Write},
    path::Path,
};

use homelab_workspace::retained::DIRECTORY;
pub(super) fn run(args: &[String]) -> Result<()> {
    let store = Store::open(Path::new(DIRECTORY))?;
    match args {
        [op] if op == "sweep" => println!("{}", store.sweep()?),
        [op, owner, conversation] if op == "read" => {
            let mut out = io::stdout().lock();
            match store.load(&key(owner, conversation))? {
                None => writeln!(out, "refs/heads/main")?,
                Some(mut cp) => {
                    writeln!(out, "{}", cp.revision)?;
                    io::copy(&mut cp.archive, &mut out)?;
                }
            }
        }
        [op, owner, conversation, revision] if op == "write" => {
            let mut pending = store.stage(&key(owner, conversation), revision)?;
            let mut input = io::stdin().lock();
            loop {
                let mut length = [0; 4];
                input.read_exact(&mut length)?;
                let length = u32::from_be_bytes(length) as u64;
                if length == 0 {
                    break;
                }
                if length > 4 << 20
                    || io::copy(&mut input.by_ref().take(length), &mut pending)? != length
                {
                    return Err("incomplete checkpoint frame".into());
                }
            }
            // The host alone emits the final empty frame, after verifying the container exit receipt.
            if input.read(&mut [0])? != 0 {
                return Err("trailing checkpoint data".into());
            }
            pending.commit()?;
        }
        _ => return Err("invalid checkpoint operation".into()),
    }
    Ok(())
}
