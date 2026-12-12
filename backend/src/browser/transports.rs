use super::{download::Download, live::QueryParams, *};
use homelab_browser::wire::viewer::{self, Clipboard, ClipboardReply};
use schemars::generate::SchemaSettings;
use serde_json::Value;

pub(crate) const DISPLAY: &str = "/api/mira/browser/display";
pub(crate) const VIEWER: &str = "/api/mira/browser/viewer";
pub(crate) const DOWNLOAD: &str = "/api/mira/browser/download";
pub(crate) const CLIPBOARD: &str = "/api/mira/browser/clipboard";

fn input<T: JsonSchema>() -> Value {
    let mut settings = SchemaSettings::draft2020_12().for_deserialize();
    settings.inline_subschemas = true;
    settings.meta_schema = None;
    json!(settings.into_generator().into_root_schema_for::<T>())
}
use crate::mcp::serialized_schema as output;

// Each action has the same protocol header. Close each complete object so TypeScript
// and JSON Schema both retain its exact properties when narrowing by action.
fn desktop_request() -> Value {
    let schema = input::<homelab_browser::wire::desktop::Request>();
    let header = schema["properties"]
        .as_object()
        .expect("desktop protocol header");
    let required = schema["required"]
        .as_array()
        .expect("required protocol header");
    let variants = schema["oneOf"]
        .as_array()
        .expect("desktop actions")
        .iter()
        .cloned()
        .map(|mut action| {
            action["properties"]
                .as_object_mut()
                .expect("desktop action")
                .extend(header.clone());
            action["required"]
                .as_array_mut()
                .expect("action discriminator")
                .extend(required.iter().cloned());
            action["additionalProperties"] = false.into();
            action
        })
        .collect::<Vec<_>>();
    json!({"title":"DesktopRequest","oneOf":variants})
}

pub(crate) fn transports() -> Vec<Value> {
    let query = input::<QueryParams>();
    let mut specs = vec![
        json!({"name":"browserDisplay","method":"GET","path":DISPLAY,"transport":"websocket","querySchema":query,"subprotocol":"binary","payloadProtocol":"mira-browser-stream"}),
        json!({"name":"browserDownload","method":"POST","path":DOWNLOAD,"transport":"http","querySchema":query,"inputSchema":input::<Download>(),"nameSchema":super::download::name_schema(),"responseMediaType":"application/octet-stream"}),
        json!({"name":"browserClipboard","method":"POST","path":CLIPBOARD,"transport":"http","querySchema":query,"inputSchema":input::<Clipboard>(),"outputSchema":output::<ClipboardReply>()}),
    ];
    let requests = input::<viewer::Request>();
    let variants = requests["oneOf"]
        .as_array()
        .expect("tagged viewer requests");
    for v in variants {
        let kind = v["properties"]["kind"]["const"]
            .as_str()
            .expect("tagged viewer kind");
        let (name, reply) = match kind {
            "preview" => ("browserViewerPreview", None),
            "viewport" => ("browserViewerViewport", Some(output::<viewer::Size>())),
            "foreground" => (
                "browserViewerForeground",
                Some(
                    json!({"anyOf":[output::<viewer::Window>(), output::<viewer::Verification>()]}),
                ),
            ),
            "devtools" => ("browserViewerDevtools", Some(output::<viewer::Window>())),
            "embed" => ("browserViewerEmbed", Some(output::<viewer::Surface>())),
            "context" => ("browserViewerContext", Some(output::<viewer::Context>())),
            "input" => ("browserViewerInput", Some(output::<viewer::Moved>())),
            "clipboard" => ("browserViewerClipboard", Some(output::<ClipboardReply>())),
            "console" => ("browserViewerConsole", Some(output::<viewer::Console>())),
            _ => unreachable!("unregistered viewer request"),
        };
        let mut op = json!({"name":name,"transport":"http","method":"POST","path":VIEWER,"discriminator":kind,"querySchema":query,"inputSchema":v});
        if let Some(reply) = reply {
            op["outputSchema"] = reply;
        }
        if matches!(kind, "preview" | "input") {
            op["responseMediaType"] = if kind == "preview" {
                json!(["image/jpeg"])
            } else {
                json!(["image/jpeg", "application/json"])
            };
            op["responseStatus"] = json!([200, 202, 204]);
            op["frameHeaders"] = json!({"document":super::viewer::DOCUMENT,"tab":super::viewer::TAB,"frame":super::viewer::FRAME,"security":super::viewer::SECURITY,"agent":super::viewer::AGENT});
        }
        if kind == "input" {
            op["keys"] = input::<viewer::Key>()["enum"].clone();
            op["modifiers"] = input::<viewer::Modifier>()["enum"].clone();
        }
        if kind == "viewport" {
            let size = &input::<viewer::Viewport>()["anyOf"][1]["properties"];
            op["limits"] = json!({"minWidth":size["width"]["minimum"],"maxWidth":size["width"]["maximum"],"minHeight":size["height"]["minimum"],"maxHeight":size["height"]["maximum"],"pixels":viewer::MAX_PIXELS});
        }
        specs.push(op);
    }
    specs.push(json!({"name":"browserCursor","transport":"http-header","header":super::viewer::CURSOR,"outputSchema":{"type":"string","enum":homelab_browser::CURSORS}}));
    use homelab_browser::wire::{desktop as d, packaged as p};
    specs.extend([
        json!({"name":"desktopRequest","transport":"webview","channel":"dashboard","inputSchema":desktop_request(),"menuEdgesSchema":input::<d::Geometry>()["properties"]["menuEdges"],"outputSchema":output::<d::Reply>()}),
        json!({"name":"desktopBrowserEvent","transport":"webview","channel":"dashboard","outputSchema":output::<d::Event>()}),
        json!({"name":"desktopChrome","transport":"webview","channel":"packaged-browser","inputSchema":input::<p::ChromeMessage>(),"outputSchema":output::<p::ChromeState>()}),
        json!({"name":"desktopVerification","transport":"webview","channel":"dashboard-verification","inputSchema":input::<d::VerificationInput>(),"outputSchema":output::<d::CancelVerification>()}),
        json!({"name":"desktopDialog","transport":"webview","channel":"packaged-dialog","inputSchema":input::<p::Decision>(),"outputSchema":output::<Option<p::Dialog>>()})
    ]);
    specs
}
