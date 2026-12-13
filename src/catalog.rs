use serde_json::{Value, json};
use std::collections::HashSet;
use std::env;
#[cfg(target_os = "macos")]
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

const DEADLINE: Duration = Duration::from_secs(8);
const MAX_OUTPUT: usize = 1_000_000;
const MAX_MODELS: usize = 500;
const MAX_PAGES: usize = 20;
const NO_ACCESS: &str = "nao_verificado";
const MODEL_NOTICE: &str = "O catálogo não verifica se sua conta pode executar cada modelo.";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Failure {
    Start,
    Timeout,
    Read,
    Limit,
    Exit,
    Protocol,
}

impl Failure {
    fn message(self) -> &'static str {
        match self {
            Self::Start => "Não foi possível iniciar a consulta local.",
            Self::Timeout => "A consulta local excedeu o tempo limite.",
            Self::Read => "A consulta local terminou sem fornecer a resposta esperada.",
            Self::Limit => "A consulta local excedeu o limite de dados ou de páginas.",
            Self::Exit => "A CLI encerrou com erro durante a consulta do catálogo.",
            Self::Protocol => "A CLI retornou um catálogo em formato não reconhecido.",
        }
    }
}

struct Probe {
    child: Option<Child>,
    input: Option<Sender<Vec<u8>>>,
    output: Receiver<Result<Vec<u8>, Failure>>,
    deadline: Instant,
}

impl Probe {
    fn spawn(command: &mut Command, deadline: Instant, interactive: bool) -> Result<Self, Failure> {
        command
            .stdin(if interactive {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|_| Failure::Start)?;
        let stdout = child.stdout.take().expect("stdout configurado");
        let stdin = child.stdin.take();
        let (out_tx, output) = mpsc::sync_channel(4);
        let mut probe = Self {
            child: Some(child),
            input: None,
            output,
            deadline,
        };

        thread::Builder::new()
            .spawn(move || {
                let mut reader = BufReader::new(stdout.take(MAX_OUTPUT as u64 + 1));
                let mut remaining = MAX_OUTPUT;
                loop {
                    let mut line = Vec::new();
                    let result = match reader.read_until(b'\n', &mut line) {
                        Ok(0) => break,
                        Ok(size) if size <= remaining => {
                            remaining -= size;
                            Ok(line)
                        }
                        Ok(_) => Err(Failure::Limit),
                        Err(_) => Err(Failure::Read),
                    };
                    let stop = result.is_err();
                    if out_tx.send(result).is_err() || stop {
                        break;
                    }
                }
            })
            .map_err(|_| Failure::Start)?;

        if let Some(mut stdin) = stdin {
            let (input, incoming) = mpsc::channel::<Vec<u8>>();
            thread::Builder::new()
                .spawn(move || {
                    for request in incoming {
                        if stdin.write_all(&request).is_err() {
                            break;
                        }
                    }
                })
                .map_err(|_| Failure::Start)?;
            probe.input = Some(input);
        }
        Ok(probe)
    }

    fn remaining(&self) -> Result<Duration, Failure> {
        self.deadline
            .checked_duration_since(Instant::now())
            .ok_or(Failure::Timeout)
    }

    fn send(&self, value: Value) -> Result<(), Failure> {
        let mut message = serde_json::to_vec(&value).map_err(|_| Failure::Protocol)?;
        message.push(b'\n');
        self.input
            .as_ref()
            .ok_or(Failure::Read)?
            .send(message)
            .map_err(|_| Failure::Read)
    }

    fn next_line(&self) -> Result<Option<Vec<u8>>, Failure> {
        match self.output.recv_timeout(self.remaining()?) {
            Ok(line) => line.map(Some),
            Err(RecvTimeoutError::Timeout) => Err(Failure::Timeout),
            Err(RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    fn response(&self, id: u64) -> Result<Value, Failure> {
        while let Some(line) = self.next_line()? {
            let message: Value = serde_json::from_slice(&line).map_err(|_| Failure::Protocol)?;
            if message["id"].as_u64() != Some(id) {
                continue;
            }
            return message.get("result").cloned().ok_or(Failure::Protocol);
        }
        Err(Failure::Read)
    }

    fn wait(&mut self) -> Result<(), Failure> {
        loop {
            let status = self
                .child
                .as_mut()
                .expect("processo aberto")
                .try_wait()
                .map_err(|_| Failure::Read)?;
            if let Some(status) = status {
                self.child = None;
                return if status.success() {
                    Ok(())
                } else {
                    Err(Failure::Exit)
                };
            }
            thread::sleep(self.remaining()?.min(Duration::from_millis(10)));
        }
    }

    fn read_all(&mut self) -> Result<Vec<u8>, Failure> {
        let mut bytes = Vec::new();
        while let Some(line) = self.next_line()? {
            bytes.extend(line);
        }
        self.wait()?;
        Ok(bytes)
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        self.input.take();
        if let Some(child) = &mut self.child {
            #[cfg(unix)]
            {
                // A sonda cria um grupo próprio, identificado pelo PID positivo do filho.
                unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Executable {
    path: PathBuf,
    source: &'static str,
}

fn executable_file(path: &Path) -> bool {
    let Ok(metadata) = path.metadata() else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

fn valid_executable(path: PathBuf, source: &'static str) -> Option<Executable> {
    (path.is_absolute() && executable_file(&path)).then_some(Executable { path, source })
}

fn on_path(name: &str) -> Option<Executable> {
    let name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.into()
    };
    env::split_paths(&env::var_os("PATH")?)
        .find_map(|directory| valid_executable(directory.join(&name), "path"))
}

fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

#[cfg(target_os = "macos")]
fn app_path(relative: &str, user_home: Option<&Path>) -> Option<Executable> {
    user_home
        .and_then(|home| valid_executable(home.join("Applications").join(relative), "app_macos"))
        .or_else(|| valid_executable(Path::new("/Applications").join(relative), "app_macos"))
}

#[cfg(target_os = "macos")]
fn claude_desktop(home: &Path) -> Option<Executable> {
    app_path("Claude.app/Contents/MacOS/Claude", Some(home))?;
    let installs = home.join("Library/Application Support/Claude/claude-code");
    let mut versions: Vec<_> = fs::read_dir(installs)
        .ok()?
        .flatten()
        .take(128)
        .filter_map(|entry| {
            if !entry.file_type().ok()?.is_dir() {
                return None;
            }
            let version = entry
                .file_name()
                .to_str()?
                .split('.')
                .map(str::parse)
                .collect::<Result<Vec<u32>, _>>()
                .ok()?;
            Some((version, entry.path()))
        })
        .collect();
    versions.sort_unstable_by(|a, b| b.cmp(a));
    for (_, version) in versions {
        let Ok(builds) = fs::read_dir(version) else {
            continue;
        };
        for build in builds.flatten().take(32) {
            if !build.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let dir = build.path();
            if !dir.join(".verified").is_file() {
                continue;
            }
            let path = dir.join("claude.app/Contents/MacOS/claude");
            if let Some(cli) = valid_executable(path, "claude_desktop") {
                return Some(cli);
            }
        }
    }
    None
}

fn find_cli(name: &str) -> Option<Executable> {
    if let Some(cli) = on_path(name) {
        return Some(cli);
    }
    let home = home();
    if let Some(cli) = home
        .as_deref()
        .and_then(|home| valid_executable(home.join(".local/bin").join(name), "instalacao_local"))
    {
        return Some(cli);
    }
    #[cfg(target_os = "macos")]
    {
        match name {
            "claude" => home.as_deref().and_then(claude_desktop),
            "codex" => app_path(
                "ChatGPT.app/Contents/Resources/codex-cli/bin/codex",
                home.as_deref(),
            ),
            _ => None,
        }
    }
    #[cfg(not(target_os = "macos"))]
    None
}

pub(crate) fn resolve_cli(name: &str) -> Option<PathBuf> {
    find_cli(name).map(|cli| cli.path)
}

pub(crate) fn command(path: &Path, directory: &Path) -> Command {
    let mut command = Command::new(path);
    command.current_dir(directory).env_clear();
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "PATH",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "TMP",
        "TEMP",
        "SystemRoot",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "CODEX_HOME",
        "CLAUDE_CONFIG_DIR",
    ] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
    command
}

fn selector(value: &Value) -> Option<&str> {
    value.as_str().filter(|value| {
        !value.is_empty()
            && value.len() <= 160
            && value.trim() == *value
            && value.as_bytes()[0].is_ascii_alphanumeric()
            && value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.:/[]()-+ ".contains(&c))
            && !["sk-", "sk_", "ghp_", "github_pat_", "xox", "AIza"]
                .iter()
                .any(|prefix| value.starts_with(prefix))
    })
}

fn model(id: &str, state: &str) -> Value {
    json!({"id": id, "estado": state, "esforcos": [], "acesso": NO_ACCESS})
}

fn push_unique(
    models: &mut Vec<Value>,
    ids: &mut HashSet<String>,
    item: Value,
) -> Result<(), Failure> {
    let id = item["id"].as_str().expect("id do modelo");
    if ids.contains(id) {
        return Ok(());
    }
    if models.len() >= MAX_MODELS {
        return Err(Failure::Limit);
    }
    ids.insert(id.to_owned());
    models.push(item);
    Ok(())
}

fn codex_models(command: &mut Command, deadline: Instant) -> Result<Vec<Value>, Failure> {
    let probe = Probe::spawn(command, deadline, true)?;
    probe.send(json!({
        "method": "initialize",
        "id": 1,
        "params": {"clientInfo": {"name": "orquestrador", "version": env!("CARGO_PKG_VERSION")}},
    }))?;
    if !probe.response(1)?.is_object() {
        return Err(Failure::Protocol);
    }
    probe.send(json!({"method": "initialized"}))?;

    let mut models = Vec::new();
    let mut ids = HashSet::new();
    let mut cursors = HashSet::new();
    let mut cursor: Option<String> = None;
    for page in 0..MAX_PAGES {
        let id = page as u64 + 2;
        let mut params = json!({"limit": 50, "includeHidden": false});
        if let Some(cursor) = &cursor {
            params["cursor"] = json!(cursor);
        }
        probe.send(json!({"method": "model/list", "id": id, "params": params}))?;
        let result = probe.response(id)?;
        for entry in result["data"].as_array().ok_or(Failure::Protocol)? {
            if entry["hidden"] == true {
                continue;
            }
            let selector = selector(&entry["model"]).or_else(|| selector(&entry["id"]));
            let Some(name) = selector else {
                return Err(Failure::Protocol);
            };
            let mut item = model(name, "listado");
            if let Some(is_default) = entry["isDefault"].as_bool() {
                item["padrao"] = json!(is_default);
            }
            if let Some(default) = effort(&entry["defaultReasoningEffort"]) {
                item["esforco_padrao"] = json!(default);
            }
            if let Some(efforts) = entry["supportedReasoningEfforts"].as_array() {
                item["esforcos"] = json!(unique_efforts(
                    efforts.iter().map(|entry| &entry["reasoningEffort"])
                ));
            }
            push_unique(&mut models, &mut ids, item)?;
        }

        if result["nextCursor"].is_null() {
            return Ok(models);
        }
        let next = result["nextCursor"].as_str().ok_or(Failure::Protocol)?;
        if next.is_empty() || next.len() > 4096 || !cursors.insert(next.to_owned()) {
            return Err(Failure::Protocol);
        }
        cursor = Some(next.to_owned());
    }
    Err(Failure::Limit)
}

fn effort(value: &Value) -> Option<&str> {
    value.as_str().filter(|value| {
        !value.is_empty()
            && value.len() <= 24
            && value
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_-".contains(&c))
    })
}

fn unique_efforts<'a>(values: impl Iterator<Item = &'a Value>) -> Vec<&'a str> {
    let mut seen = HashSet::new();
    values
        .filter_map(effort)
        .filter(|value| seen.insert(*value))
        .collect()
}

fn agy_models(bytes: &[u8]) -> Result<Vec<Value>, Failure> {
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::Protocol)?;
    let mut models = Vec::new();
    let mut ids = HashSet::new();
    for line in text.lines() {
        let Some((id, _)) = line.split_once('\t') else {
            continue;
        };
        let name = Value::String(id.trim().into());
        if let Some(id) = selector(&name) {
            push_unique(&mut models, &mut ids, model(id, "listado"))?;
        }
    }
    if models.is_empty() {
        return Err(Failure::Protocol);
    }
    Ok(models)
}

// Anthropic documents Query.supportedModels() and allows supplying the CLI path.
// The input iterator never emits an SDKUserMessage.
const CLAUDE_PROBE: &str = r#"
import { pathToFileURL } from "node:url";
const [sdk, cli] = process.argv.slice(1);
const { query } = await import(pathToFileURL(sdk).href);
async function* noMessages() {
  await new Promise(() => {});
}
const session = query({
  prompt: noMessages(),
  options: {
    cwd: process.cwd(),
    pathToClaudeCodeExecutable: cli,
    persistSession: false,
    settingSources: [],
    tools: [],
    plugins: [],
    mcpServers: {},
    strictMcpConfig: true,
    settings: { disableAllHooks: true },
  },
});
try {
  const models = await session.supportedModels();
  console.log(JSON.stringify(models));
} finally {
  session.close();
}
"#;

fn find_node() -> Option<Executable> {
    let node = on_path("node").or_else(|| {
        home().and_then(|home| {
            valid_executable(home.join(".local/node/bin/node"), "instalacao_local")
        })
    });
    #[cfg(target_os = "macos")]
    let node = node.or_else(|| app_path("ChatGPT.app/Contents/Resources/node", home().as_deref()));
    node
}

fn claude_sdk(node: &Path) -> Option<PathBuf> {
    let node = node.canonicalize().ok()?;
    let prefix = node.parent()?.parent()?;
    let mut roots = vec![prefix.join("lib/node_modules"), prefix.join("node_modules")];
    if let Some(home) = home() {
        roots.push(home.join(".local/lib/node_modules"));
        roots.push(home.join(".local/share/orquestrador/node_modules"));
    }
    #[cfg(unix)]
    roots.extend(
        [
            "/opt/homebrew/lib/node_modules",
            "/usr/local/lib/node_modules",
            "/usr/lib/node_modules",
        ]
        .into_iter()
        .map(PathBuf::from),
    );
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata).join("npm/node_modules"));
    }
    roots.into_iter().find_map(|root| {
        let path = root.join("@anthropic-ai/claude-agent-sdk/sdk.mjs");
        (path.is_absolute() && path.is_file()).then_some(path)
    })
}

fn claude_models(bytes: &[u8]) -> Result<Vec<Value>, Failure> {
    let entries: Vec<Value> = serde_json::from_slice(bytes).map_err(|_| Failure::Protocol)?;
    let mut models = Vec::new();
    let mut ids = HashSet::new();
    for entry in &entries {
        let id = selector(&entry["value"]).ok_or(Failure::Protocol)?;
        let mut item = model(id, "listado");
        if let Some(efforts) = entry["supportedEffortLevels"].as_array() {
            item["esforcos"] = json!(unique_efforts(efforts.iter()));
        }
        push_unique(&mut models, &mut ids, item)?;
    }
    Ok(models)
}

fn provider(
    id: &str,
    cli: Option<&Executable>,
    origin: &str,
    state: &str,
    models: Vec<Value>,
    warnings: Vec<&str>,
) -> Value {
    json!({
        "id": id,
        "disponivel": cli.is_some(),
        "origem_cli": cli.map(|exe| exe.source),
        "origem": origin,
        "estado": state,
        "modelos_confirmados": state == "listado",
        "modelos": models,
        "avisos": warnings,
    })
}

fn unavailable(id: &str) -> Value {
    provider(
        id,
        None,
        "nenhuma",
        "indisponivel",
        vec![],
        vec!["CLI não localizada."],
    )
}

fn reported(
    id: &str,
    cli: &Executable,
    source: &str,
    result: Result<Vec<Value>, Failure>,
) -> Value {
    match result {
        Ok(models) => provider(id, Some(cli), source, "listado", models, vec![MODEL_NOTICE]),
        Err(failure) => {
            let mut entry = provider(
                id,
                Some(cli),
                source,
                "erro",
                vec![],
                vec![failure.message(), MODEL_NOTICE],
            );
            entry["erro"] = json!(failure.message());
            entry
        }
    }
}

fn discover_codex(directory: &Path, deadline: Instant) -> Value {
    let Some(cli) = find_cli("codex") else {
        return unavailable("codex");
    };
    let mut command = command(&cli.path, directory);
    command.args([
        "app-server",
        "-c",
        "mcp_servers={}",
        "-c",
        "analytics.enabled=false",
    ]);
    reported(
        "codex",
        &cli,
        "codex_app_server",
        codex_models(&mut command, deadline),
    )
}

fn discover_agy(directory: &Path, deadline: Instant) -> Value {
    let Some(cli) = find_cli("agy") else {
        return unavailable("agy");
    };
    let mut command = command(&cli.path, directory);
    command.arg("models");
    let result = Probe::spawn(&mut command, deadline, false)
        .and_then(|mut probe| probe.read_all())
        .and_then(|bytes| agy_models(&bytes));
    reported("agy", &cli, "agy_models", result)
}

fn manual_claude(cli: &Executable, failure: Option<Failure>) -> Value {
    let models = ["sonnet", "opus", "haiku"]
        .into_iter()
        .map(|id| model(id, "manual"))
        .collect();
    let reason = failure.map_or(
        "Claude Agent SDK oficial não localizado. Os aliases abaixo são opções manuais.",
        Failure::message,
    );
    let mut entry = provider(
        "claude",
        Some(cli),
        "aliases_documentados",
        "manual",
        models,
        vec![reason, MODEL_NOTICE],
    );
    if let Some(failure) = failure {
        entry["erro"] = json!(failure.message());
    }
    entry
}

fn discover_claude(directory: &Path, deadline: Instant) -> Value {
    let Some(cli) = find_cli("claude") else {
        return unavailable("claude");
    };
    let Some((node, sdk)) =
        find_node().and_then(|node| claude_sdk(&node.path).map(|sdk| (node, sdk)))
    else {
        return manual_claude(&cli, None);
    };

    match query_claude(&node.path, &sdk, &cli.path, directory, deadline) {
        Ok(models) => reported("claude", &cli, "claude_agent_sdk", Ok(models)),
        Err(failure) => manual_claude(&cli, Some(failure)),
    }
}

fn query_claude(
    node: &Path,
    sdk: &Path,
    cli: &Path,
    directory: &Path,
    deadline: Instant,
) -> Result<Vec<Value>, Failure> {
    let mut command = command(node, directory);
    command
        .args(["--input-type=module", "--eval", CLAUDE_PROBE, "--"])
        .arg(sdk)
        .arg(cli);
    let mut probe = Probe::spawn(&mut command, deadline, false)?;
    claude_models(&probe.read_all()?)
}

pub(crate) fn discover() -> Value {
    discover_for(&["codex", "agy", "claude"])
}

pub(crate) fn discover_for(ids: &[&str]) -> Value {
    let Ok(directory) = tempfile::tempdir() else {
        return json!({"clis": ids.iter().map(|id| provider(
            id, find_cli(id).as_ref(), "nenhuma", "erro", vec![],
            vec!["Não foi possível criar a pasta temporária para a descoberta."],
        )).collect::<Vec<_>>()});
    };
    let deadline = Instant::now() + DEADLINE;
    let clis = thread::scope(|scope| {
        let path = directory.path();
        let probes: Vec<_> = ids
            .iter()
            .copied()
            .map(|id| {
                scope.spawn(move || match id {
                    "codex" => discover_codex(path, deadline),
                    "claude" => discover_claude(path, deadline),
                    "agy" => discover_agy(path, deadline),
                    _ => unavailable(id),
                })
            })
            .collect();
        ids.iter()
            .copied()
            .zip(probes)
            .map(|(id, probe)| {
                probe.join().unwrap_or_else(|_| {
                    provider(
                        id,
                        find_cli(id).as_ref(),
                        "nenhuma",
                        "erro",
                        vec![],
                        vec!["A descoberta local foi interrompida."],
                    )
                })
            })
            .collect::<Vec<_>>()
    });
    json!({"clis": clis})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agy_aceita_tsv_e_omite_dados_nao_listados() {
        let models = agy_models(
            b"Banner sem separador\ngemini-um\tPrimeiro\ngemini-dois\tSegundo\ngemini-um\tDuplicado\nsk-credencial\tdesc\n",
        )
        .unwrap();
        assert_eq!(
            models,
            vec![
                model("gemini-um", "listado"),
                model("gemini-dois", "listado")
            ]
        );
        assert_eq!(agy_models(b"sem linhas de dados"), Err(Failure::Protocol));
    }

    #[test]
    fn claude_preserva_apenas_os_esforcos_publicados_e_nao_afirma_acesso() {
        let models = claude_models(
            br#"[
            {"value":"opus","supportedEffortLevels":["high","low","high"],"supportsEffort":true},
            {"value":"haiku","supportsEffort":true}
        ]"#,
        )
        .unwrap();
        assert_eq!(models[0]["esforcos"], json!(["high", "low"]));
        assert_eq!(models[1]["esforcos"], json!([]));
        assert_eq!(models[1]["acesso"], NO_ACCESS);
        assert!(models[1].get("padrao").is_none());
        let cli = Executable {
            path: PathBuf::new(),
            source: "claude_desktop",
        };
        let fallback = manual_claude(&cli, Some(Failure::Timeout));
        assert_eq!(fallback["estado"], "manual");
        assert_eq!(fallback["modelos_confirmados"], false);
        assert_eq!(fallback["origem_cli"], "claude_desktop");
        assert_eq!(fallback["modelos"][0]["estado"], "manual");
        assert_eq!(fallback["erro"], Failure::Timeout.message());
    }

    #[cfg(unix)]
    #[test]
    fn codex_pagina_sem_iniciar_thread_de_inferencia() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", r#"
            IFS= read -r init
            case "$init" in *'"method":"initialize"'*) ;; *) exit 10;; esac
            printf '%s\n' '{"id":1,"result":{"userAgent":"mock"}}'
            IFS= read -r ready
            case "$ready" in *'"method":"initialized"'*) ;; *) exit 11;; esac
            IFS= read -r first
            case "$first" in *'"method":"model/list"'*) ;; *) exit 12;; esac
            printf '%s\n' '{"method":"notice","params":{}}'
            printf '%s\n' '{"id":2,"result":{"nextCursor":"segunda","data":[{"model":"gpt-teste-a","isDefault":true,"defaultReasoningEffort":"medium","supportedReasoningEfforts":[{"reasoningEffort":"medium"},{"reasoningEffort":"high"}]}]}}'
            IFS= read -r second
            case "$second" in *'"cursor":"segunda"'*) ;; *) exit 13;; esac
            printf '%s\n' '{"id":3,"result":{"nextCursor":null,"data":[{"id":"gpt-teste-a"},{"id":"gpt-teste-b"},{"id":"oculto","hidden":true}]}}'
        "#]);
        let models = codex_models(&mut command, Instant::now() + Duration::from_secs(2)).unwrap();
        assert_eq!(models.len(), 2);
        assert_eq!(models[0]["padrao"], true);
        assert_eq!(models[0]["esforco_padrao"], "medium");
        assert_eq!(models[0]["esforcos"], json!(["medium", "high"]));
        assert_eq!(models[1], model("gpt-teste-b", "listado"));
    }

    #[cfg(unix)]
    #[test]
    fn processo_lento_e_encerrado_e_saida_grande_e_recusada() {
        let started = Instant::now();
        let deadline = started + Duration::from_millis(75);
        let mut slow = Command::new("/bin/sh");
        slow.args(["-c", "/bin/sleep 20 & wait"]);
        let mut probe = Probe::spawn(&mut slow, deadline, false).unwrap();
        assert_eq!(probe.read_all(), Err(Failure::Timeout));
        drop(probe);
        assert!(started.elapsed() < Duration::from_secs(2));

        let mut noisy = Command::new("/usr/bin/head");
        noisy.args(["-c", "1000001", "/dev/zero"]);
        let mut probe =
            Probe::spawn(&mut noisy, Instant::now() + Duration::from_secs(2), false).unwrap();
        assert_eq!(probe.read_all(), Err(Failure::Limit));
    }

    #[test]
    #[ignore = "sonda as CLIs disponíveis na máquina, sem inferência"]
    fn smoke_catalogo_local() {
        let catalog = discover();
        for cli in catalog["clis"].as_array().unwrap() {
            println!(
                "{}: {}, origem={}, modelos={}",
                cli["id"],
                cli["estado"],
                cli["origem"],
                cli["modelos"].as_array().unwrap().len()
            );
        }
        assert_eq!(catalog["clis"].as_array().unwrap().len(), 3);
    }

    #[test]
    #[ignore = "exige uma instalação temporária do SDK oficial indicada em ORQUESTRADOR_TEST_CLAUDE_SDK"]
    fn smoke_claude_sdk_local() {
        let sdk = env::var_os("ORQUESTRADOR_TEST_CLAUDE_SDK")
            .map(PathBuf::from)
            .unwrap();
        let node = find_node().unwrap();
        let cli = find_cli("claude").unwrap();
        let directory = tempfile::tempdir().unwrap();
        let models = query_claude(
            &node.path,
            &sdk,
            &cli.path,
            directory.path(),
            Instant::now() + DEADLINE,
        )
        .unwrap();
        println!(
            "Claude Code via {} e SDK oficial: {} entradas",
            cli.source,
            models.len()
        );
        assert!(!models.is_empty());
    }
}
