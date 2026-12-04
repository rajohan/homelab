use std::{
    fs, io,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tokio::net::{UnixListener, UnixStream};
pub(crate) struct SocketFile {
    path: PathBuf,
    dev: u64,
    ino: u64,
}
impl Drop for SocketFile {
    fn drop(&mut self) {
        if fs::symlink_metadata(&self.path).is_ok_and(|m| {
            m.file_type().is_socket() && m.dev() == self.dev && m.ino() == self.ino
        }) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
pub(crate) async fn listen(path: &Path) -> io::Result<(UnixListener, SocketFile)> {
    let parent = path.parent().expect("Unix socket has a parent");
    if parent.canonicalize()? != parent
        || parent.metadata()?.permissions().mode() & 0o077 != 0
    {
        return Err(io::Error::other("Use a private service socket directory."));
    }
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_socket() => {
            match UnixStream::connect(path).await {
                Ok(_) => return Err(io::ErrorKind::AddrInUse.into()),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                    ) => {}
                Err(e) => return Err(e),
            }
            let stale = SocketFile {
                path: path.into(),
                dev: m.dev(),
                ino: m.ino(),
            };
            drop(stale);
        }
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let listener = UnixListener::bind(path)?;
    let m = fs::symlink_metadata(path)?;
    let file = SocketFile {
        path: path.into(),
        dev: m.dev(),
        ino: m.ino(),
    };
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok((listener, file))
}
