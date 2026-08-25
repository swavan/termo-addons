//! Kubernetes explorer addon for termo.
//!
//! The addon deliberately stays inside termo's extension host API. It discovers
//! connection/profile scripts from the user's termo script library, lets the
//! user pick a default namespace or all namespaces, and sends kubectl browse / inspect
//! commands to the terminal via `terminal.runCommand`.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::sync::{Mutex, OnceLock};

use serde_json::{json, Value};
use swavan_extension_host::abi::{self, ExtBuf};

const MANIFEST: &str = include_str!("../manifest.json");

const KINDS: &[(&str, &str, bool)] = &[
    ("all", "All objects", false),
    ("pods", "Pods", false),
    ("deployments", "Deployments", false),
    ("statefulsets", "StatefulSets", false),
    ("daemonsets", "DaemonSets", false),
    ("services", "Services", false),
    ("ingress", "Ingress", false),
    ("configmaps", "ConfigMaps", false),
    ("secrets", "Secrets", true),
    ("events", "Events", false),
    ("nodes", "Nodes", false),
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct ScriptProfile {
    name: String,
    path: String,
}

#[derive(Clone, Debug)]
struct AppState {
    profiles: Vec<ScriptProfile>,
    selected_profile: Option<String>,
    namespace: String,
    all_namespaces: bool,
    selected_kind: String,
    show_secrets: bool,
    profile_menu_open: bool,
    ns_menu_open: bool,
    kind_menu_open: bool,
    last_message: String,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            selected_profile: None,
            namespace: "default".to_string(),
            all_namespaces: false,
            selected_kind: "pods".to_string(),
            show_secrets: false,
            profile_menu_open: false,
            ns_menu_open: false,
            kind_menu_open: false,
            last_message: "Click Refresh to discover termo scripts under kubernetes/ or k8s/."
                .to_string(),
        }
    }
}

static STATE: OnceLock<Mutex<AppState>> = OnceLock::new();
static MANIFEST_CSTRING: OnceLock<CString> = OnceLock::new();

fn state() -> &'static Mutex<AppState> {
    STATE.get_or_init(|| Mutex::new(AppState::default()))
}

fn string_to_extbuf(s: String) -> ExtBuf {
    let bytes = s.into_bytes();
    let len = bytes.len();
    let boxed = bytes.into_boxed_slice();
    ExtBuf {
        data: Box::into_raw(boxed).cast::<u8>(),
        len,
    }
}

unsafe fn c_str_to_str<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        ""
    } else {
        CStr::from_ptr(ptr).to_str().unwrap_or("")
    }
}

fn display_script_name(path_or_name: &str) -> String {
    let trimmed = path_or_name.trim_matches('/');
    let no_ext = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches(".sh")
        .trim_end_matches(".bash")
        .trim_end_matches(".zsh");
    no_ext.replace(['_', '-'], " ")
}

fn is_kube_script(name: &str, path: &str) -> bool {
    let hay = format!("{} {}", name.to_lowercase(), path.to_lowercase());
    hay.contains("kubernetes/")
        || hay.contains("k8s/")
        || hay.contains("kube/")
        || hay.contains("kubectl")
        || hay.contains("cluster")
}

fn apply_host_responses(state_json: &str, st: &mut AppState) {
    let Ok(v) = serde_json::from_str::<Value>(state_json) else {
        return;
    };
    let Some(responses) = v.get("host_responses").and_then(Value::as_array) else {
        return;
    };
    for response in responses {
        let id = response
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if id != "scripts" {
            continue;
        }
        if !response.get("ok").and_then(Value::as_bool).unwrap_or(false) {
            st.last_message = response
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Could not read termo script library")
                .to_string();
            continue;
        }
        let Some(items) = response.get("result").and_then(Value::as_array) else {
            continue;
        };
        let mut profiles = Vec::new();
        for item in items {
            let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
            let path = item.get("path").and_then(Value::as_str).unwrap_or_default();
            if path.is_empty() || !is_kube_script(name, path) {
                continue;
            }
            profiles.push(ScriptProfile {
                name: if name.is_empty() {
                    display_script_name(path)
                } else {
                    display_script_name(name)
                },
                path: path.to_string(),
            });
        }
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        profiles.dedup_by(|a, b| a.path == b.path);
        st.profiles = profiles;
        if st.selected_profile.is_none() {
            st.selected_profile = st.profiles.first().map(|p| p.path.clone());
        }
        st.last_message = if st.profiles.is_empty() {
            "No Kubernetes scripts found. Add scripts under kubernetes/, k8s/, kube/, or with cluster/kubectl in the name.".to_string()
        } else {
            format!("Loaded {} Kubernetes profile script(s).", st.profiles.len())
        };
    }
}

fn selected_profile(st: &AppState) -> Option<&ScriptProfile> {
    st.selected_profile
        .as_ref()
        .and_then(|path| st.profiles.iter().find(|p| &p.path == path))
}

fn kind_label(kind: &str) -> &'static str {
    KINDS
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map(|(_, l, _)| *l)
        .unwrap_or("Pods")
}

fn current_ns_label(st: &AppState) -> String {
    if st.all_namespaces {
        "all namespaces".to_string()
    } else {
        st.namespace.clone()
    }
}

fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn source_prefix(st: &AppState) -> String {
    selected_profile(st)
        .map(|p| {
            format!(
                "if [ -f {path} ]; then . {path}; fi; ",
                path = sh_quote(&p.path)
            )
        })
        .unwrap_or_default()
}

fn kubectl_prefix(st: &AppState) -> String {
    let source = source_prefix(st);
    let ns = if st.selected_kind == "nodes" {
        "".to_string()
    } else if st.all_namespaces {
        "-A".to_string()
    } else {
        format!("-n {}", sh_quote(&st.namespace))
    };
    if ns.is_empty() {
        format!("{}kubectl", source)
    } else {
        format!("{}kubectl {}", source, ns)
    }
}

fn kubectl_no_namespace(st: &AppState) -> String {
    format!("{}kubectl", source_prefix(st))
}

fn browse_command(st: &AppState) -> String {
    let kind = st.selected_kind.as_str();
    let prefix = kubectl_prefix(st);
    match kind {
        "events" => format!("{} get events --sort-by=.lastTimestamp", prefix),
        "secrets" if !st.show_secrets => format!("{} get secrets", prefix),
        _ => format!("{} get {} -o wide", prefix, kind),
    }
}

fn inspect_command(st: &AppState) -> String {
    let kind = st.selected_kind.as_str();
    let prefix = kubectl_prefix(st);
    match kind {
        "all" => format!("{} describe all", prefix),
        "events" => format!("{} get events --sort-by=.lastTimestamp -o yaml", prefix),
        "secrets" if !st.show_secrets => format!("{} get secrets -o yaml", prefix),
        _ => format!("{} describe {}", prefix, kind),
    }
}

fn yaml_command(st: &AppState) -> String {
    let prefix = kubectl_prefix(st);
    format!("{} get {} -o yaml", prefix, st.selected_kind)
}

fn run_action_request(id: &str, command: String) -> Value {
    json!({
        "toast": format!("Running {id} in terminal"),
        "host_request": [{
            "id": format!("run-{id}"),
            "method": "terminal.runCommand",
            "params": { "command": format!("bash -lc {}", sh_quote(&command)) }
        }]
    })
}

fn scripts_request() -> Value {
    json!({
        "host_request": [{
            "id": "scripts",
            "method": "library.list",
            "params": { "kind": "scripts" }
        }]
    })
}

fn handle_event_batch(event_json: &str) -> Value {
    let mut st = state().lock().expect("state lock");
    let Ok(v) = serde_json::from_str::<Value>(event_json) else {
        return json!({});
    };
    let events = v
        .get("events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut action: Option<Value> = None;

    for event in events {
        let widget = event
            .get("widget")
            .and_then(Value::as_str)
            .unwrap_or_default();
        match widget {
            "refresh" | "k8s_refresh" => {
                st.last_message = "Refreshing Kubernetes profile scripts…".to_string();
                action = Some(scripts_request());
            }
            "profile_menu" => st.profile_menu_open = !st.profile_menu_open,
            "ns_menu" => st.ns_menu_open = !st.ns_menu_open,
            "kind_menu" => st.kind_menu_open = !st.kind_menu_open,
            "ns_default" => {
                st.namespace = "default".to_string();
                st.all_namespaces = false;
                st.ns_menu_open = false;
            }
            "ns_kube_system" => {
                st.namespace = "kube-system".to_string();
                st.all_namespaces = false;
                st.ns_menu_open = false;
            }
            "ns_kube_public" => {
                st.namespace = "kube-public".to_string();
                st.all_namespaces = false;
                st.ns_menu_open = false;
            }
            "ns_all" => {
                st.all_namespaces = true;
                st.ns_menu_open = false;
            }
            "toggle_secrets" => st.show_secrets = !st.show_secrets,
            "browse" => action = Some(run_action_request("browse", browse_command(&st))),
            "inspect" => action = Some(run_action_request("inspect", inspect_command(&st))),
            "yaml" => action = Some(run_action_request("yaml", yaml_command(&st))),
            "ctx" => {
                action = Some(run_action_request(
                    "context",
                    format!(
                        "{} config current-context && {} get ns",
                        kubectl_no_namespace(&st),
                        kubectl_no_namespace(&st)
                    ),
                ))
            }
            w if w.starts_with("profile:") => {
                st.selected_profile = Some(w.trim_start_matches("profile:").to_string());
                st.profile_menu_open = false;
            }
            w if w.starts_with("kind:") => {
                st.selected_kind = w.trim_start_matches("kind:").to_string();
                st.kind_menu_open = false;
            }
            _ => {}
        }
    }
    action.unwrap_or_else(|| json!({}))
}

fn text(text: impl Into<String>, style: &str) -> Value {
    json!({"type":"text","text":text.into(),"style":style})
}

fn button(id: &str, label: impl Into<String>, style: &str) -> Value {
    json!({"type":"button","id":id,"label":label.into(),"style":style})
}

fn divider() -> Value {
    json!({"type":"divider"})
}

fn dropdown(id: &str, trigger: impl Into<String>, open: bool, items: Vec<Value>) -> Value {
    json!({"type":"dropdown","id":id,"trigger":trigger.into(),"open":open,"items":items})
}

fn row(children: Vec<Value>) -> Value {
    json!({"type":"row","gap":6,"children":children})
}

fn render_tree(state_json: &str) -> String {
    let mut st = state().lock().expect("state lock");
    apply_host_responses(state_json, &mut st);

    let profile_trigger = selected_profile(&st)
        .map(|p| format!("Cluster script: {}", p.name))
        .unwrap_or_else(|| "Cluster script: none".to_string());
    let profile_items: Vec<Value> = if st.profiles.is_empty() {
        vec![json!({"id":"k8s_refresh","label":"Refresh scripts"})]
    } else {
        st.profiles
            .iter()
            .map(|p| json!({"id":format!("profile:{}", p.path),"label":p.name}))
            .collect()
    };
    let kind_items: Vec<Value> = KINDS
        .iter()
        .map(|(kind, label, danger)| json!({"id":format!("kind:{kind}"),"label":label,"danger":danger}))
        .collect();

    let mut children = vec![
        text("Kubernetes", "heading"),
        text(
            "Explore clusters from termo using your own sourceable profile scripts + kubectl.",
            "dim",
        ),
        row(vec![
            button("k8s_refresh", "Refresh", "secondary"),
            button("ctx", "Context & namespaces", "secondary"),
        ]),
        dropdown(
            "profile_menu",
            profile_trigger,
            st.profile_menu_open,
            profile_items,
        ),
        dropdown(
            "ns_menu",
            format!("Namespace: {}", current_ns_label(&st)),
            st.ns_menu_open,
            vec![
                json!({"id":"ns_default","label":"default"}),
                json!({"id":"ns_kube_system","label":"kube-system"}),
                json!({"id":"ns_kube_public","label":"kube-public"}),
                json!({"id":"ns_all","label":"All namespaces"}),
            ],
        ),
        dropdown(
            "kind_menu",
            format!("Object kind: {}", kind_label(&st.selected_kind)),
            st.kind_menu_open,
            kind_items,
        ),
        row(vec![
            button("browse", "Get objects", "primary"),
            button("inspect", "Inspect/describe", "secondary"),
            button("yaml", "YAML", "secondary"),
        ]),
        json!({"type":"toggle","id":"toggle_secrets","label":"Allow secret YAML output","on":st.show_secrets}),
        divider(),
        text(format!("Status: {}", st.last_message), "dim"),
        json!({"type":"markdown","text":"How to configure multiple clusters:\n\n1. Add sourceable termo scripts such as `kubernetes/prod.sh`, `kubernetes/staging.sh`, or `k8s/dev.sh`.\n2. Each script can export `KUBECONFIG`, switch context, or set env vars. Example: `export KUBECONFIG=$HOME/.kube/prod && kubectl config use-context prod`.\n3. Pick a script above, choose namespace/kind, then browse or inspect. Commands run in termo's terminal so you can continue with kubectl directly."}),
    ];

    if st.selected_kind == "secrets" && !st.show_secrets {
        children.insert(
            8,
            text(
                "Secrets are listed by name only until 'Allow secret YAML output' is enabled.",
                "dim",
            ),
        );
    }

    let tree = json!({
        "v": 1,
        "root": {"type":"scroll","children":[{"type":"column","gap":8,"pad":10,"children":children}]}
    });
    serde_json::to_string(&tree).unwrap_or_else(|_| {
        "{\"v\":1,\"root\":{\"type\":\"text\",\"text\":\"Kubernetes render error\"}}".to_string()
    })
}

#[no_mangle]
pub extern "C" fn swavan_ext_abi_version() -> u32 {
    abi::CURRENT
}

#[no_mangle]
pub extern "C" fn swavan_ext_manifest_json() -> *const c_char {
    MANIFEST_CSTRING
        .get_or_init(|| CString::new(MANIFEST).expect("manifest has no interior nul"))
        .as_ptr()
}

/// # Safety
/// `state_json` must be a valid NUL-terminated C string when non-null.
#[no_mangle]
pub unsafe extern "C" fn swavan_ext_view(state_json: *const c_char) -> ExtBuf {
    match std::panic::catch_unwind(|| render_tree(c_str_to_str(state_json))) {
        Ok(json) => string_to_extbuf(json),
        Err(_) => ExtBuf::empty(),
    }
}

/// # Safety
/// `event_batch_json` must be a valid NUL-terminated C string when non-null.
#[no_mangle]
pub unsafe extern "C" fn swavan_ext_on_event(event_batch_json: *const c_char) -> ExtBuf {
    match std::panic::catch_unwind(|| {
        serde_json::to_string(&handle_event_batch(c_str_to_str(event_batch_json)))
            .unwrap_or_else(|_| "{}".to_string())
    }) {
        Ok(json) => string_to_extbuf(json),
        Err(_) => ExtBuf::empty(),
    }
}

/// # Safety
/// `state_json` must be a valid NUL-terminated C string when non-null.
#[no_mangle]
pub unsafe extern "C" fn swavan_ext_tab_view(
    _tab_id: *const c_char,
    state_json: *const c_char,
) -> ExtBuf {
    swavan_ext_view(state_json)
}

/// # Safety
/// `event_batch_json` must be a valid NUL-terminated C string when non-null.
#[no_mangle]
pub unsafe extern "C" fn swavan_ext_tab_on_event(
    _tab_id: *const c_char,
    event_batch_json: *const c_char,
) -> ExtBuf {
    swavan_ext_on_event(event_batch_json)
}

/// # Safety
/// `key` and `value` must be valid NUL-terminated C strings when non-null.
#[no_mangle]
pub unsafe extern "C" fn swavan_ext_on_secret(_key: *const c_char, _value: *const c_char) {}

/// # Safety
/// `buf` must have been allocated by this library.
#[no_mangle]
pub unsafe extern "C" fn swavan_ext_free(buf: ExtBuf) {
    if buf.data.is_null() || buf.len == 0 {
        return;
    }
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
        buf.data, buf.len,
    )));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_and_render_are_valid_json() {
        serde_json::from_str::<Value>(MANIFEST).unwrap();
        let tree = render_tree("{}");
        let parsed: Value = serde_json::from_str(&tree).unwrap();
        assert_eq!(parsed["v"], 1);
        assert_eq!(parsed["root"]["type"], "scroll");
    }

    #[test]
    fn learns_kube_profiles_from_script_library_response() {
        let mut st = AppState::default();
        apply_host_responses(
            r#"{"host_responses":[{"id":"scripts","ok":true,"result":[{"name":"kubernetes/prod.sh","path":"/scripts/kubernetes/prod.sh"},{"name":"notes/foo","path":"/scripts/notes/foo"}]}]}"#,
            &mut st,
        );
        assert_eq!(st.profiles.len(), 1);
        assert_eq!(st.profiles[0].name, "prod");
        assert_eq!(
            st.selected_profile.as_deref(),
            Some("/scripts/kubernetes/prod.sh")
        );
    }

    #[test]
    fn browse_command_sources_profile_and_applies_namespace() {
        let st = AppState {
            profiles: vec![ScriptProfile {
                name: "prod".into(),
                path: "/tmp/prod.sh".into(),
            }],
            selected_profile: Some("/tmp/prod.sh".into()),
            namespace: "apps".into(),
            selected_kind: "deployments".into(),
            ..AppState::default()
        };
        let cmd = browse_command(&st);
        assert!(cmd.contains(". '/tmp/prod.sh'"));
        assert!(cmd.contains("kubectl -n 'apps' get deployments -o wide"));
    }

    #[test]
    fn event_generates_terminal_run_command() {
        let action = handle_event_batch(r#"{"events":[{"widget":"browse","kind":"click"}]}"#);
        assert_eq!(action["host_request"][0]["method"], "terminal.runCommand");
        assert!(action["host_request"][0]["params"]["command"]
            .as_str()
            .unwrap()
            .contains("kubectl"));
    }
}
