use crate::{Result, bun, command};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::{HashMap, hash_map::Entry},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

const DESTINATION: &str = "packages/contracts/src/generated";
const ARTIFACTS: &[&str] = &[
    "tools.ts",
    "http.ts",
    "httpValidators.js",
    "httpValidators.d.ts",
];
const GENERATION_INPUTS: &[&str] = &[
    "backend",
    "docs/*.md",
    "packages/contracts/src/*.json",
    "apps/mira/src/server/skills/packages.json",
    "Cargo.toml",
    "Cargo.lock",
    ".cargo",
    "rust-toolchain.toml",
    "xtask",
    "package.json",
    "bun.lock",
    "bunfig.toml",
    ".bun-version",
    ".bun-revision",
];
const COMPILER: &str = "node_modules/json-schema-to-typescript/dist/src/cli.js";
const EMPTY_OBJECT: &str = "empty-object.json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tool {
    name: String,
    input_schema: Value,
    output_schema: Option<Value>,
}

fn strict_empty_objects(schema: &mut Value) {
    match schema {
        Value::Object(object) => {
            if object.get("type").and_then(Value::as_str) == Some("object")
                && object.get("additionalProperties") == Some(&Value::Bool(false))
                && !object.contains_key("patternProperties")
                && !["allOf", "oneOf", "anyOf", "$ref"]
                    .iter()
                    .any(|key| object.contains_key(*key))
                && object
                    .get("properties")
                    .and_then(Value::as_object)
                    .is_none_or(Map::is_empty)
            {
                if object.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "$schema"
                            | "title"
                            | "properties"
                            | "type"
                            | "additionalProperties"
                    )
                }) {
                    *schema = json!({"$ref": EMPTY_OBJECT});
                    return;
                }
                object.insert("tsType".into(), "{ [key: string]: never }".into());
            } else {
                object.values_mut().for_each(strict_empty_objects);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strict_empty_objects),
        _ => {}
    }
}

fn catalog<T: serde::de::DeserializeOwned>(
    package: &str,
    variable: &str,
    verb: &str,
) -> std::result::Result<T, Box<dyn std::error::Error>> {
    let mut backend = if let Some(path) = std::env::var_os(variable) {
        Command::new(path)
    } else {
        let mut cargo = Command::new("cargo");
        cargo.args(["run", "--locked", "--quiet", "--package", package, "--"]);
        cargo
    };
    let raw = backend.arg(verb).output()?;
    if !raw.status.success() {
        return Err(String::from_utf8_lossy(&raw.stderr).into_owned().into());
    }
    Ok(serde_json::from_slice(&raw.stdout)?)
}

// The TS compiler identifies a referenced schema by its document and JSON pointer.
// Reusing that document also reuses the declaration and preserves its local references.
fn schema_document<'a>(
    dir: &Path,
    documents: &'a mut HashMap<Vec<u8>, String>,
    name: String,
    schema: &Value,
) -> std::result::Result<&'a str, Box<dyn std::error::Error>> {
    Ok(match documents.entry(serde_json::to_vec(schema)?) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => {
            fs::write(dir.join(&name), entry.key())?;
            entry.insert(name)
        }
    })
}

fn generate_tools(dir: &Path) -> Result {
    let tools: Vec<Tool> = catalog(
        "homelab-backend",
        "HOMELAB_CONTRACT_BINARY",
        "contract-schemas",
    )?;
    let mut entries = Map::new();
    let mut documents = HashMap::new();
    let mut runtime_constants = Vec::new();
    for mut tool in tools {
        let name = tool.name;
        if !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err(format!("Unexpected tool name: {name}").into());
        }
        // Separate schema documents preserve each tool's local JSON Pointer references.
        const SORT_IDS: &str = "/properties/sort/properties/id/enum";
        let constant = match name.as_str() {
            "calendar_create" => Some(("calendarFields", "/properties")),
            "tasks_create" => Some(("taskFields", "/properties")),
            "tasks_addProgress" => Some(("taskProgressFields", "/properties")),
            "tasks_references" => Some(("taskReferenceFields", "/properties")),
            "ops_updates_list" => Some(("updateSortColumns", SORT_IDS)),
            "ops_alerts_list" => Some(("incidentSortColumns", SORT_IDS)),
            "ops_backups_snapshots" => Some(("snapshotSortColumns", SORT_IDS)),
            "ops_jobs_list" => Some(("jobSortColumns", SORT_IDS)),
            "ops_infrastructure_history" => {
                Some(("historyRanges", "/properties/range/enum"))
            }
            "mira_voice_preview" => Some(("miraVoiceNames", "/$defs/Voice/enum")),
            "mira_runtime_settings" => Some((
                "miraContextLimits",
                "/$defs/Settings/properties/contextLimit/anyOf/0/enum",
            )),
            _ => None,
        };
        if let Some((export, path)) = constant {
            let value = tool
                .input_schema
                .pointer(path)
                .ok_or_else(|| format!("Missing {path} in the contract for {name}"))?;
            runtime_constants.push((export, serde_json::to_string(value)?));
        }
        if name == "ops_schedules_update" {
            let schedule = tool
                .input_schema
                .pointer("/properties/schedule")
                .ok_or("Missing schedule configuration in the update contract")?;
            let maximum = schedule["oneOf"]
                .as_array()
                .and_then(|variants| {
                    variants.iter().find_map(|variant| {
                        variant.pointer("/properties/expression/maxLength")
                    })
                })
                .ok_or("Missing cron expression limit in the schedule contract")?;
            runtime_constants
                .push(("cronExpressionMaxLength", serde_json::to_string(maximum)?));
            fs::write(dir.join("schedule.json"), serde_json::to_vec(schedule)?)?;
        }
        strict_empty_objects(&mut tool.input_schema);
        let input_file = schema_document(
            dir,
            &mut documents,
            format!("{name}.input.json"),
            &tool.input_schema,
        )?;
        let mut fields = Map::from_iter([("input".into(), json!({"$ref":input_file}))]);
        {
            let mut output = tool
                .output_schema
                .ok_or_else(|| format!("Missing MCP output schema for {name}"))?;
            strict_empty_objects(&mut output);
            // Each paged operation owns its full result but shares the same
            // self-contained projection. Give the compiler one document for it.
            if let Some(page) = output.pointer_mut("/$defs/Projected") {
                let file = schema_document(
                    dir,
                    &mut documents,
                    format!("{name}.projected.json"),
                    page,
                )?;
                *page = json!({"$ref": file});
            }
            let file = schema_document(
                dir,
                &mut documents,
                format!("{name}.output.json"),
                &output,
            )?;
            fields.insert(
                "output".into(),
                json!({"$ref":format!("{file}#/properties/result")}),
            );
            for (definition, key) in
                [("Unpaged", "unpagedOutput"), ("Operator", "operatorOutput")]
            {
                let pointer = format!("/$defs/{definition}");
                if output.pointer(&pointer).is_some() {
                    fields
                        .insert(key.into(), json!({"$ref":format!("{file}#{pointer}")}));
                }
            }
        }
        let required: Vec<_> = fields.keys().cloned().collect();
        let entry = json!({"type":"object", "properties":fields, "required":required, "additionalProperties":false});
        if entries.insert(name.clone(), entry).is_some() {
            return Err(format!("Duplicate tool name: {name}").into());
        }
    }
    compile_types(
        dir,
        "tools",
        "ToolContracts",
        entries,
        documents.len(),
        runtime_constants,
    )
}

fn compile_types(
    dir: &Path,
    file: &str,
    title: &str,
    entries: Map<String, Value>,
    document_count: usize,
    constants: Vec<(&str, String)>,
) -> Result {
    fs::write(
        dir.join(EMPTY_OBJECT),
        serde_json::to_vec(&json!({
            "title":"Empty", "type":"object", "additionalProperties":false,
            "tsType":"{ [key: string]: never }"
        }))?,
    )?;
    let required: Vec<_> = entries.keys().cloned().collect();
    let manifest = json!({"title":title, "type":"object","properties":entries,"required":required,"additionalProperties":false});
    let input = dir.join(format!("{file}.json"));
    let output = dir.join(format!("{file}.raw.ts"));
    fs::write(&input, serde_json::to_vec(&manifest)?)?;
    let compiler =
        std::env::var_os("HOMELAB_CONTRACT_COMPILER").unwrap_or_else(|| COMPILER.into());
    command(
        bun()
            .arg("--no-env-file")
            .arg(compiler)
            .arg("--input")
            .arg(input)
            .arg("--output")
            .arg(&output)
            // The manifest references the deduplicated local schemas and EMPTY_OBJECT.
            .arg(format!(
                "--$refOptions.maxExternalDocuments={}",
                document_count + 1
            ))
            .args([
                "--$refOptions.resolve.http=false",
                "--no-format",
                "--maxItems=-1",
                "--bannerComment=// Generated by cargo xtask-build contracts.",
            ]),
    )?;
    let mut source = fs::OpenOptions::new().append(true).open(&output)?;
    for (export, value) in constants {
        writeln!(source, "\nexport const {export} = {value} as const;")?;
    }
    drop(source);
    command(
        bun()
            .args([
                "fmt",
                "--no-script",
                "--stdin-filepath",
                &format!("{DESTINATION}/{file}.ts"),
            ])
            .stdin(fs::File::open(&output)?)
            .stdout(fs::File::create(dir.join(format!("{file}.ts")))?),
    )
}

fn generate_transports(dir: &Path) -> Result {
    let mut operations: Vec<Map<String, Value>> = catalog(
        "homelab-backend",
        "HOMELAB_CONTRACT_BINARY",
        "transport-schemas",
    )?;
    operations.extend(catalog::<Vec<_>>(
        "homelab-auth",
        "HOMELAB_AUTH_CONTRACT_BINARY",
        "contract-schemas",
    )?);
    let raw = dir.join("transports.json");
    operations.sort_by(|a, b| {
        a.get("name")
            .and_then(Value::as_str)
            .cmp(&b.get("name").and_then(Value::as_str))
    });
    fs::write(&raw, serde_json::to_vec(&operations)?)?;
    let mut entries = Map::new();
    let mut metadata = Map::new();
    let mut documents = HashMap::new();
    for mut operation in operations {
        let Value::String(name) =
            operation.remove("name").ok_or("Transport has no name")?
        else {
            return Err("Transport name must be a string".into());
        };
        if name.is_empty()
            || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            return Err(format!("Invalid transport name: {name}").into());
        }
        let mut fields = Map::new();
        let mut descriptor = Map::new();
        for (key, mut value) in operation {
            if let Some(slot) = key.strip_suffix("Schema") {
                if slot.is_empty() || !slot.bytes().all(|c| c.is_ascii_alphanumeric()) {
                    return Err(format!("Invalid schema field {key} in {name}").into());
                }
                strict_empty_objects(&mut value);
                let filename = schema_document(
                    dir,
                    &mut documents,
                    format!("transport.{name}.{slot}.json"),
                    &value,
                )?;
                fields.insert(slot.to_owned(), json!({"$ref":filename}));
            } else {
                descriptor.insert(key, value);
            }
        }
        let required: Vec<_> = fields.keys().cloned().collect();
        let entry = json!({"type":"object","properties":fields,"required":required,"additionalProperties":false});
        if entries.insert(name.clone(), entry).is_some() {
            return Err(format!("Duplicate transport name: {name}").into());
        }
        metadata.insert(name, Value::Object(descriptor));
    }
    compile_types(
        dir,
        "http",
        "HttpContracts",
        entries,
        documents.len(),
        vec![("httpOperations", serde_json::to_string(&metadata)?)],
    )?;
    command(
        bun()
            .arg("--no-env-file")
            .arg("xtask/assets/compileHttpValidators.ts")
            .arg(raw)
            .arg(dir)
            .arg(dir.join("schedule.json")),
    )
}

fn changed(paths: &[&str]) -> std::result::Result<bool, Box<dyn std::error::Error>> {
    match Command::new("git")
        .args(["diff", "--quiet", "--"])
        .args(paths)
        .status()?
        .code()
    {
        Some(0) => {
            let others = Command::new("git")
                .args(["ls-files", "--others", "--exclude-standard", "-z", "--"])
                .args(paths)
                .output()?;
            if !others.status.success() {
                return Err("Could not list unstaged generation sources.".into());
            }
            Ok(!others.stdout.is_empty())
        }
        Some(1) => Ok(true),
        _ => Err("Could not compare the checkout with the Git index.".into()),
    }
}

fn from_index(dir: &Path) -> Result {
    let checkout = dir.join("staged");
    fs::create_dir(&checkout)?;
    let prefix = format!(
        "--prefix={}/",
        checkout.display().to_string().replace('\\', "/")
    );
    command(
        Command::new("git")
            .args(["checkout-index", "--all"])
            .arg(prefix),
    )?;
    let root = std::env::current_dir()?;
    let target = root.join(
        std::env::var_os("CARGO_TARGET_DIR")
            .map_or_else(|| PathBuf::from("target"), PathBuf::from),
    );
    let mut cargo = Command::new("cargo");
    cargo
        .current_dir(&checkout)
        // The running hook can keep the checkout's xtask executable locked on Windows.
        // Share incremental compilation while placing the staged executables in scratch.
        .env("CARGO_TARGET_DIR", dir.join("bin"))
        .env(
            "CARGO_BUILD_BUILD_DIR",
            std::env::var_os("CARGO_BUILD_BUILD_DIR").map_or(target, |p| root.join(p)),
        )
        .env_remove("HOMELAB_CONTRACT_BINARY")
        .env_remove("HOMELAB_AUTH_CONTRACT_BINARY")
        .env_remove("HOMELAB_CONTRACT_COMPILER")
        .args(["xtask-build", "contracts"]);
    if changed(&["package.json", "bun.lock"])? {
        command(bun().current_dir(&checkout).args([
            "install",
            "--frozen-lockfile",
            "--ignore-scripts",
        ]))?;
    } else {
        cargo.env("HOMELAB_CONTRACT_COMPILER", root.join(COMPILER));
        cargo.env("NODE_PATH", root.join("node_modules"));
    }
    command(&mut cargo)?;
    for file in ARTIFACTS {
        fs::copy(checkout.join(DESTINATION).join(file), dir.join(file))?;
    }
    Ok(())
}

fn write_generated(path: &Path, bytes: &[u8]) -> Result {
    let parent = path.parent().ok_or("Missing generated package path.")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.persist(path)?;
    Ok(())
}

pub(super) fn run(args: &[String]) -> Result {
    let mode = match args {
        [] => "",
        [mode] if mode == "--check" || mode == "--staged" => mode,
        _ => return Err("Use contracts [--check | --staged].".into()),
    };
    let dir = tempfile::tempdir()?;
    if mode == "--staged" && changed(GENERATION_INPUTS)? {
        from_index(dir.path())?;
    } else {
        generate_tools(dir.path())?;
        generate_transports(dir.path())?;
    }
    for name in ARTIFACTS {
        let target = format!("{DESTINATION}/{name}");
        let staged = dir.path().join(name);
        publish(&target, &staged, mode)?;
    }
    Ok(())
}

fn publish(target: &str, staged: &Path, mode: &str) -> Result {
    let path = Path::new(target);
    let generated = fs::read(staged)?;
    let current = match fs::read(path) {
        Ok(current) => Some(current),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if current.as_deref() != Some(&generated) {
        if mode == "--check" {
            return Err(
                format!("{target} is stale. Run cargo xtask-build contracts.").into(),
            );
        }
        if mode == "--staged" && changed(&[target])? {
            // Preserve a separately regenerated working copy for unstaged source edits.
            let object = Command::new("git")
                .args(["hash-object", "-w", "--"])
                .arg(staged)
                .output()?;
            if !object.status.success() {
                return Err("Could not stage generated contracts.".into());
            }
            let id = std::str::from_utf8(&object.stdout)?.trim();
            return command(Command::new("git").args([
                "update-index",
                "--add",
                "--cacheinfo",
                &format!("100644,{id},{target}"),
            ]));
        }
        write_generated(path, &generated)?;
    }
    if mode == "--staged" {
        command(Command::new("git").args(["add", "--", target]))?;
    }
    Ok(())
}
