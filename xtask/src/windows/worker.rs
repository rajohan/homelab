//! Stage the vendor C ABI implementation consumed by the native Rust worker.
use super::*;
pub(super) fn driver(b: &Build, dir: &Path) -> Result {
    let name = "@trycua/cua-driver-win32-x64-msvc";
    let version = string(&b.metadata["dependencies"]["@trycua/cua-driver"])?;
    let sdk = b.root.join("node_modules/@trycua/cua-driver");
    let meta: Value = serde_json::from_slice(&fs::read(sdk.join("package.json"))?)?;
    if meta["version"] != version || meta["optionalDependencies"][name] != version {
        return Err("Unexpected Windows driver dependency".into());
    }
    let platform = [sdk, b.root.clone()]
        .into_iter()
        .map(|p| p.join("node_modules").join(name))
        .find(|p| p.join("package.json").is_file())
        .ok_or("Missing locked Windows driver package")?;
    let meta: Value = serde_json::from_slice(&fs::read(platform.join("package.json"))?)?;
    if meta["name"] != name || meta["version"] != version {
        return Err("Unexpected native SDK identity".into());
    }
    for name in ["cua_driver_sdk.dll", "node-runtime-NOTICE.md"] {
        copy_new(&platform.join(name), &dir.join(name))?;
    }
    Ok(())
}
