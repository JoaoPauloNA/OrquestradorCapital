use crate::catalog;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const MAX_PROMPT: usize = 256 * 1024;
const MAX_RESPONSE: usize = 256 * 1024;
#[cfg(unix)]
const MAX_STDOUT: usize = 2 * 1024 * 1024;
#[cfg(unix)]
const MAX_STDERR: usize = 512 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RunError {
    InvalidConfiguration,
    UnsupportedCli,
    Unavailable,
    StartFailed,
    TimedOut,
    Cancelled,
    OutputLimit,
    ProviderFailed,
    InvalidResponse,
}

impl RunError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            Self::InvalidConfiguration => "invalid_configuration",
            Self::UnsupportedCli => "unsupported_cli",
            Self::Unavailable => "unavailable",
            Self::StartFailed => "start_failed",
            Self::TimedOut => "timed_out",
            Self::Cancelled => "cancelled",
            Self::OutputLimit => "output_limit",
            Self::ProviderFailed => "provider_failed",
            Self::InvalidResponse => "invalid_response",
        }
    }

    pub(crate) fn message(&self) -> &'static str {
        match self {
            Self::InvalidConfiguration => "Confira o modelo, o esforço e o texto da tarefa.",
            Self::UnsupportedCli => "Esta CLI não oferece execução textual no painel.",
            Self::Unavailable => "A CLI selecionada não foi localizada.",
            Self::StartFailed => "Não foi possível iniciar a CLI no ambiente de execução.",
            Self::TimedOut => "A execução excedeu o tempo limite.",
            Self::Cancelled => "A execução foi cancelada.",
            Self::OutputLimit => "A CLI excedeu o limite de saída.",
            Self::ProviderFailed => "A CLI encerrou a execução com erro.",
            Self::InvalidResponse => "A CLI não retornou uma resposta textual reconhecida.",
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct RunOutput {
    pub response: String,
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub cost_usd: Option<f64>,
}

#[derive(Clone, Copy)]
enum Provider {
    Codex,
    Claude,
}

impl Provider {
    fn from_name(cli: &str) -> Result<Self, RunError> {
        match cli {
            "codex" => Ok(Self::Codex),
            "claude" => Ok(Self::Claude),
            _ => Err(RunError::UnsupportedCli),
        }
    }

    fn accepts_effort(self, effort: &str) -> bool {
        matches!(effort, "low" | "medium" | "high" | "xhigh" | "max")
            || matches!(self, Self::Codex)
                && matches!(effort, "none" | "minimal" | "ultra" | "persistent")
    }

    #[cfg(unix)]
    fn configure(
        self,
        command: &mut std::process::Command,
        model: &str,
        effort: &str,
        images: usize,
    ) {
        match self {
            Self::Codex => {
                command.args([
                    "exec",
                    "--json",
                    "--color",
                    "never",
                    "--skip-git-repo-check",
                    "--ephemeral",
                    "--ignore-user-config",
                    "--ignore-rules",
                    "--sandbox",
                    "read-only",
                    "-c",
                    "approval_policy=\"never\"",
                    "-c",
                    "mcp_servers={}",
                    "-c",
                    "web_search=\"disabled\"",
                    "-c",
                    "analytics.enabled=false",
                    "-c",
                    "project_doc_max_bytes=0",
                    "-c",
                    "skills.include_instructions=false",
                    "-c",
                    "skills.bundled.enabled=false",
                    "-c",
                    "shell_environment_policy.inherit=\"none\"",
                    "-c",
                    "features.shell_tool=false",
                    "-c",
                    "features.shell_snapshot=false",
                    "-c",
                    "features.unified_exec=false",
                    "-c",
                    "features.apps=false",
                    "-c",
                    "features.mcp_connection_sharing=false",
                    "-c",
                    "features.skill_mcp_dependency_install=false",
                    "-c",
                    "features.plugins=false",
                    "-c",
                    "features.hooks=false",
                    "-c",
                    "features.multi_agent=false",
                    "-c",
                    "features.multi_agent_v2=false",
                    "-c",
                    "features.image_generation=false",
                    "-c",
                    "features.memories=false",
                    "-c",
                    "features.daemon_auto_start=false",
                    "--model",
                    model,
                    "-c",
                ]);
                command.arg(format!("model_reasoning_effort=\"{effort}\""));
                for i in 0..images {
                    command.arg("--image").arg(format!("qa-{i}.png"));
                }
                command.arg("-");
            }
            Self::Claude => {
                command.args([
                    "-p",
                    "--input-format",
                    if images>0 {"stream-json"} else {"text"},
                    "--output-format",
                    if images>0 {"stream-json"} else {"json"},
                    "--no-session-persistence",
                    "--strict-mcp-config",
                    "--mcp-config",
                    "{\"mcpServers\":{}}",
                    "--setting-sources",
                    "",
                    "--settings",
                    r#"{"disableAllHooks":true,"disableClaudeAiConnectors":true,"disableRemoteControl":true,"permissions":{"blockReadsOutsideWorkingDirectories":true,"blockWritesOutsideWorkingDirectories":true,"denyInsteadOfPrompting":true}}"#,
                    "--safe-mode",
                    "--restricted",
                    "--tools",
                    "",
                    "--disable-slash-commands",
                    "--no-chrome",
                    "--permission-mode",
                    "dontAsk",
                    "--permission-prompts",
                    "none",
                    "--model",
                    model,
                    "--effort",
                    effort,
                ]);
                if images > 0 {
                    command.arg("--verbose");
                }
                // Claude locates the signed-in macOS user's Keychain via this identity.
                #[cfg(target_os = "macos")]
                for key in ["USER", "LOGNAME"] {
                    if let Some(value) = std::env::var_os(key) {
                        command.env(key, value);
                    }
                }
                command
                    .env("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1")
                    .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
                    .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
            }
        }
        let auth_keys: &[_] = match self {
            Self::Codex => &["CODEX_API_KEY", "OPENAI_API_KEY"],
            Self::Claude => &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"],
        };
        for key in auth_keys {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
    }

    fn parse(self, bytes: &[u8]) -> Result<RunOutput, RunError> {
        match self {
            Self::Codex => codex_output(bytes),
            Self::Claude => claude_output(bytes),
        }
    }
}

pub(crate) fn validate(cli: &str, model: &str, effort: &str) -> Result<(), RunError> {
    let provider = Provider::from_name(cli)?;
    if !provider.accepts_effort(effort)
        || model.len() > 160
        || model.trim() != model
        || !model
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        || !model
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.:/@[]()-+ ".contains(&c))
        || ["sk-", "sk_", "ghp_", "github_pat_", "xox", "AIza"]
            .iter()
            .any(|prefix| model.starts_with(prefix))
    {
        return Err(RunError::InvalidConfiguration);
    }
    Ok(())
}

pub(crate) fn supports(cli: &str, model: &str, effort: &str) -> Result<(), RunError> {
    validate(cli, model, effort)?;
    if !cfg!(unix) {
        return Err(RunError::UnsupportedCli);
    }
    catalog::resolve_cli(cli).ok_or(RunError::Unavailable)?;
    Ok(())
}

pub(crate) struct Input<'a> {
    pub prompt: &'a str,
    pub captures: &'a [crate::visual::Capture],
}

pub(crate) fn run(
    cli: &str,
    model: &str,
    effort: &str,
    Input { prompt, captures }: Input<'_>,
    project_root: &Path,
    timeout: Duration,
    cancelled: &AtomicBool,
) -> Result<RunOutput, RunError> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or(RunError::InvalidConfiguration)?;
    check_deadline(deadline, cancelled)?;
    validate(cli, model, effort)?;
    if prompt.len() > MAX_PROMPT || prompt.trim().is_empty() || prompt.contains('\0') {
        return Err(RunError::InvalidConfiguration);
    }
    #[cfg(not(unix))]
    {
        let _ = project_root;
        Err(RunError::UnsupportedCli)
    }
    #[cfg(unix)]
    {
        let provider = Provider::from_name(cli)?;
        let executable = catalog::resolve_cli(cli).ok_or(RunError::Unavailable)?;
        let project = project_root
            .canonicalize()
            .map_err(|_| RunError::StartFailed)?;
        let temp_root = Path::new("/tmp")
            .canonicalize()
            .map_err(|_| RunError::StartFailed)?;
        if temp_root.starts_with(&project) {
            return Err(RunError::StartFailed);
        }
        let directory = tempfile::tempdir_in(temp_root).map_err(|_| RunError::StartFailed)?;
        let mut command = provider_command(&executable, directory.path(), &project);
        command.env("TMPDIR", directory.path());
        command.env("TMP", directory.path());
        command.env("TEMP", directory.path());
        provider.configure(&mut command, model, effort, captures.len());
        let payload;
        let input = if captures.is_empty() {
            prompt.as_bytes()
        } else {
            match provider {
                Provider::Codex => {
                    for (i, capture) in captures.iter().enumerate() {
                        std::fs::write(directory.path().join(format!("qa-{i}.png")), &capture.png)
                            .map_err(|_| RunError::StartFailed)?;
                    }
                    prompt.as_bytes()
                }
                Provider::Claude => {
                    use base64::prelude::*;
                    use serde_json::json;
                    let mut content:Vec<_>=captures.iter().map(|c|json!({"type":"image","source":{"type":"base64","media_type":"image/png","data":BASE64_STANDARD.encode(&c.png)}})).collect();
                    content.push(json!({"type":"text","text":prompt}));
                    payload = format!(
                        "{}\n",
                        json!({"type":"user","message":{"role":"user","content":content}})
                    );
                    payload.as_bytes()
                }
            }
        };
        let bytes = process::execute(command, input, deadline, cancelled)?;
        provider.parse(&bytes)
    }
}

fn check_deadline(deadline: Instant, cancelled: &AtomicBool) -> Result<(), RunError> {
    if cancelled.load(Ordering::Acquire) {
        Err(RunError::Cancelled)
    } else if Instant::now() >= deadline {
        Err(RunError::TimedOut)
    } else {
        Ok(())
    }
}

#[cfg(unix)]
fn provider_command(executable: &Path, directory: &Path, project: &Path) -> std::process::Command {
    #[cfg(target_os = "macos")]
    {
        let mut command = catalog::command(Path::new("/usr/bin/sandbox-exec"), directory);
        let mut param = std::ffi::OsString::from("PROJECT_ROOT=");
        param.push(project);
        command
            .arg("-D")
            .arg(param)
            .args([
                "-p",
                r#"(version 1) (allow default) (deny file-write* (subpath (param "PROJECT_ROOT")))"#,
            ])
            .arg(executable);
        command
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = project;
        catalog::command(executable, directory)
    }
}

fn codex_output(bytes: &[u8]) -> Result<RunOutput, RunError> {
    let mut answer = None;
    let mut completion = None;
    for line in bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
    {
        let event: Value = serde_json::from_slice(line).map_err(|_| RunError::InvalidResponse)?;
        match event["type"].as_str() {
            Some("item.completed")
                if event["item"]["type"] == "agent_message" && completion.is_none() =>
            {
                answer = event["item"]["text"].as_str().map(str::to_owned);
            }
            Some("turn.completed") if completion.is_none() => completion = Some(event),
            Some("turn.completed") => return Err(RunError::InvalidResponse),
            Some("turn.failed" | "error") => return Err(RunError::ProviderFailed),
            Some(_) => {}
            None => return Err(RunError::InvalidResponse),
        }
    }
    let event = completion.ok_or(RunError::InvalidResponse)?;
    let usage = &event["usage"];
    finish(
        answer,
        usage,
        usage["cached_input_tokens"].as_u64(),
        event["cost_usd"]
            .as_f64()
            .or_else(|| usage["cost_usd"].as_f64()),
    )
}

fn claude_output(bytes: &[u8]) -> Result<RunOutput, RunError> {
    // In stream-json only the last result is authoritative.
    let mut events = serde_json::Deserializer::from_slice(bytes).into_iter::<Value>();
    let mut last = None;
    for event in &mut events {
        let event = event.map_err(|_| RunError::InvalidResponse)?;
        if event["type"] == "result" {
            if last.is_some() {
                return Err(RunError::InvalidResponse);
            }
            last = Some(event);
        }
    }
    let event = last.ok_or(RunError::InvalidResponse)?;

    if event["is_error"] == true || event["subtype"] != "success" {
        return Err(RunError::ProviderFailed);
    }
    let usage = &event["usage"];
    let mut result = finish(
        event["result"].as_str().map(str::to_owned),
        usage,
        usage["cache_read_input_tokens"].as_u64(),
        event["total_cost_usd"].as_f64(),
    )?;
    // Claude reports uncached input separately. Count cache writes and reads once.
    for field in ["cache_creation_input_tokens", "cache_read_input_tokens"] {
        if let Some(count) = usage.get(field) {
            result.input_tokens = result
                .input_tokens
                .and_then(|n| n.checked_add(count.as_u64()?));
        }
    }
    Ok(result)
}

fn finish(
    response: Option<String>,
    usage: &Value,
    cached_input_tokens: Option<u64>,
    cost_usd: Option<f64>,
) -> Result<RunOutput, RunError> {
    let response = response
        .filter(|response| !response.trim().is_empty())
        .ok_or(RunError::InvalidResponse)?;
    if response.len() > MAX_RESPONSE {
        return Err(RunError::OutputLimit);
    }

    Ok(RunOutput {
        response,
        input_tokens: usage["input_tokens"].as_u64(),
        output_tokens: usage["output_tokens"].as_u64(),
        cached_input_tokens,
        cost_usd: cost_usd.filter(|cost| cost.is_finite() && *cost >= 0.0),
    })
}

#[cfg(unix)]
mod process {
    use super::*;
    use std::io::{self, Read, Write};
    use std::os::fd::{AsRawFd, RawFd};
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};

    struct ProcessGroup(Child);

    impl Drop for ProcessGroup {
        fn drop(&mut self) {
            let group = -(self.0.id() as libc::pid_t);
            // process_group(0) cria um grupo próprio para o filho e seus descendentes.
            unsafe { libc::kill(group, libc::SIGKILL) };
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    pub(super) fn execute(
        mut command: Command,
        mut prompt: &[u8],
        deadline: Instant,
        cancelled: &AtomicBool,
    ) -> Result<Vec<u8>, RunError> {
        check_deadline(deadline, cancelled)?;
        let mut process = ProcessGroup(
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .process_group(0)
                .spawn()
                .map_err(|_| RunError::StartFailed)?,
        );
        let mut input = process.0.stdin.take();
        let mut output = process.0.stdout.take();
        let mut errors = process.0.stderr.take();
        for fd in [raw_fd(&input), raw_fd(&output), raw_fd(&errors)] {
            nonblocking(fd)?;
        }
        let mut bytes = Vec::new();
        let mut errors_size = 0;
        let mut buffer = [0; 8192];

        loop {
            check_deadline(deadline, cancelled)?;
            if input.is_none() && output.is_none() && errors.is_none() {
                let status = process.0.try_wait().map_err(|_| RunError::ProviderFailed)?;
                if let Some(status) = status {
                    return if !status.success() {
                        Err(RunError::ProviderFailed)
                    } else if !prompt.is_empty() {
                        Err(RunError::InvalidResponse)
                    } else {
                        Ok(bytes)
                    };
                }
            }

            let mut fds = [
                poll_descriptor(raw_fd(&input), libc::POLLOUT),
                poll_descriptor(raw_fd(&output), libc::POLLIN),
                poll_descriptor(raw_fd(&errors), libc::POLLIN),
            ];
            let remaining = deadline.saturating_duration_since(Instant::now());
            let delay_ms = remaining.as_millis().clamp(1, 25) as libc::c_int;
            // fds aponta para três descritores válidos; poll ignora os descritores negativos.
            if unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, delay_ms) } < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(RunError::ProviderFailed);
            }
            if fds[0].revents != 0
                && let Some(pipe) = &mut input
            {
                match pipe.write(prompt) {
                    Ok(written) => {
                        prompt = &prompt[written..];
                        if prompt.is_empty() || written == 0 {
                            input.take();
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
                        input.take();
                    }
                    Err(error) if retry(&error) => {}
                    Err(_) => return Err(RunError::ProviderFailed),
                }
            }
            if fds[1].revents != 0
                && let Some(pipe) = &mut output
            {
                match pipe.read(&mut buffer) {
                    Ok(0) => {
                        output.take();
                    }
                    Ok(size) => {
                        if bytes.len() + size > MAX_STDOUT {
                            return Err(RunError::OutputLimit);
                        }
                        bytes.extend_from_slice(&buffer[..size]);
                    }
                    Err(error) if retry(&error) => {}
                    Err(_) => return Err(RunError::ProviderFailed),
                }
            }
            if fds[2].revents != 0
                && let Some(pipe) = &mut errors
            {
                match pipe.read(&mut buffer) {
                    Ok(0) => {
                        errors.take();
                    }
                    Ok(size) => {
                        errors_size += size;
                        if errors_size > MAX_STDERR {
                            return Err(RunError::OutputLimit);
                        }
                    }
                    Err(error) if retry(&error) => {}
                    Err(_) => return Err(RunError::ProviderFailed),
                }
            }
        }
    }

    fn nonblocking(fd: RawFd) -> Result<(), RunError> {
        // Os descritores pertencem aos pipes que permanecem abertos durante estas chamadas.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
            return Err(RunError::StartFailed);
        }
        Ok(())
    }

    fn raw_fd(pipe: &Option<impl AsRawFd>) -> RawFd {
        pipe.as_ref().map_or(-1, AsRawFd::as_raw_fd)
    }

    fn poll_descriptor(fd: RawFd, events: libc::c_short) -> libc::pollfd {
        libc::pollfd {
            fd,
            events,
            revents: 0,
        }
    }

    fn retry(error: &io::Error) -> bool {
        matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
        )
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    #[test]
    fn codex_le_a_mensagem_final_e_o_uso() {
        let output = Provider::Codex
            .parse(
                br#"{"type":"thread.started","thread_id":"privado"}
{"type":"item.completed","item":{"type":"agent_message","text":"intermediario"}}
{"type":"item.completed","item":{"type":"reasoning","text":"raciocinio privado"}}
{"type":"item.completed","item":{"type":"agent_message","text":"resposta final"}}
{"type":"turn.completed","usage":{"input_tokens":42,"cached_input_tokens":8,"output_tokens":5}}"#,
            )
            .unwrap();
        assert_eq!(
            output,
            RunOutput {
                response: "resposta final".into(),
                input_tokens: Some(42),
                cached_input_tokens: Some(8),
                output_tokens: Some(5),
                cost_usd: None,
            }
        );
        assert_eq!(
            Provider::Codex.parse(br#"{"type":"turn.failed","error":{"message":"segredo"}}"#),
            Err(RunError::ProviderFailed)
        );
    }

    #[test]
    fn claude_le_apenas_resultado_e_metricas() {
        let output = Provider::Claude.parse(br#"{"type":"result","subtype":"success","is_error":false,"result":"resposta","total_cost_usd":0.012,"usage":{"input_tokens":12,"output_tokens":4,"cache_read_input_tokens":3,"cache_creation_input_tokens":7}}"#).unwrap();
        assert_eq!(
            output,
            RunOutput {
                response: "resposta".into(),
                input_tokens: Some(22),
                cached_input_tokens: Some(3),
                output_tokens: Some(4),
                cost_usd: Some(0.012),
            }
        );
        let err = Provider::Claude
            .parse(br#"{"type":"result","subtype":"error_during_execution","is_error":true,"result":"chave privada"}"#)
            .unwrap_err();
        assert_eq!(err, RunError::ProviderFailed);
        assert!(!err.message().contains("chave"));
    }

    #[test]
    fn exige_parametros_explicitos_reconhecidos() {
        assert_eq!(validate("codex", "gpt-teste", "xhigh"), Ok(()));
        assert_eq!(validate("codex", "gpt-teste", "ultra"), Ok(()));
        assert_eq!(validate("codex", "gpt-teste", "persistent"), Ok(()));
        assert_eq!(validate("claude", "sonnet[1m]", "high"), Ok(()));
        assert_eq!(
            validate("codex", "gpt-teste", ""),
            Err(RunError::InvalidConfiguration)
        );
        assert_eq!(
            validate("claude", "--settings", "high"),
            Err(RunError::InvalidConfiguration)
        );
        assert_eq!(
            validate("claude", "sonnet", "none"),
            Err(RunError::InvalidConfiguration)
        );
        assert_eq!(
            validate("agy", "gemini", "high"),
            Err(RunError::UnsupportedCli)
        );
    }

    #[test]
    fn fixtures_recebem_prompt_via_stdin_em_diretorio_separado() {
        let workspace = tempfile::tempdir().unwrap();
        let project = workspace.path().join("projeto");
        let directory = workspace.path().join("sessao");
        fs::create_dir(&project).unwrap();
        fs::create_dir(&directory).unwrap();
        let fixture = workspace.path().join("fixture");
        fs::write(
            &fixture,
            r#"#!/bin/sh
set -eu
[ "$PWD" = "$SESSION" ]
[ "$(/bin/cat)" = 'prompt privado' ]
case " $* " in *'prompt privado'*) exit 2 ;; esac
if [ "$CHECK_WRITE" = 1 ] && (printf x > "$PROJECT/nao-pode") 2>/dev/null; then exit 3; fi
case "$1" in
  exec)
    case " $* " in
      *' --sandbox read-only '*' --model gpt-teste '*'model_reasoning_effort="high" - ') ;;
      *) exit 4 ;;
    esac
    printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"ok"}}' '{"type":"turn.completed"}'
    ;;
  -p)
    case " $* " in
      *' --strict-mcp-config '*' --permission-mode dontAsk '*' --model sonnet --effort high ') ;;
      *) exit 5 ;;
    esac
    printf '%s\n' '{"type":"result","subtype":"success","result":"ok"}'
    ;;
  *) exit 6 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&fixture, fs::Permissions::from_mode(0o700)).unwrap();
        let project = project.canonicalize().unwrap();
        let directory = directory.canonicalize().unwrap();
        for (provider, model) in [(Provider::Codex, "gpt-teste"), (Provider::Claude, "sonnet")] {
            let mut command = provider_command(&fixture, &directory, &project);
            command
                .env("PROJECT", &project)
                .env("SESSION", &directory)
                .env(
                    "CHECK_WRITE",
                    if cfg!(target_os = "macos") { "1" } else { "0" },
                );
            provider.configure(&mut command, model, "high", 0);
            let result = process::execute(
                command,
                b"prompt privado",
                Instant::now() + Duration::from_secs(4),
                &AtomicBool::new(false),
            )
            .unwrap();
            assert_eq!(provider.parse(&result).unwrap().response, "ok");
        }
        assert!(!project.join("nao-pode").exists());
    }

    #[test]
    fn timeout_e_cancelamento_interrompem_descendentes() {
        for should_cancel in [false, true] {
            let directory = tempfile::tempdir().unwrap();
            let pidfile = directory.path().join("child.pid");
            let mut command = Command::new("/bin/sh");
            command
                .args([
                    "-c",
                    "/bin/sleep 30 & printf '%s' \"$!\" > \"$1\"; wait",
                    "fixture",
                ])
                .arg(&pidfile);
            let cancel = AtomicBool::new(false);
            std::thread::scope(|scope| {
                if should_cancel {
                    scope.spawn(|| {
                        let deadline = Instant::now() + Duration::from_secs(1);
                        while fs::read_to_string(&pidfile).unwrap_or_default().is_empty()
                            && Instant::now() < deadline
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        cancel.store(true, Ordering::Release);
                    });
                }
                let timeout = Duration::from_millis(if should_cancel { 2000 } else { 250 });
                let result = process::execute(command, b"texto", Instant::now() + timeout, &cancel);
                assert_eq!(
                    result,
                    Err(if should_cancel {
                        RunError::Cancelled
                    } else {
                        RunError::TimedOut
                    })
                );
            });
            let pid: libc::pid_t = fs::read_to_string(pidfile).unwrap().parse().unwrap();
            let cleanup = Instant::now() + Duration::from_secs(2);
            while unsafe { libc::kill(pid, 0) } == 0 && Instant::now() < cleanup {
                // No Linux, processos já mortos podem permanecer zumbis enquanto aguardam o PID 1.
                if fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
                    stat.rsplit_once(") ")
                        .is_some_and(|(_, state)| state.starts_with('Z'))
                }) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            if unsafe { libc::kill(pid, 0) } == 0 {
                let stat = fs::read_to_string(format!("/proc/{pid}/stat"));
                assert!(stat.is_ok_and(|stat| {
                    stat.rsplit_once(") ")
                        .is_some_and(|(_, state)| state.starts_with('Z'))
                }));
            }
        }
    }

    #[test]
    fn saida_excessiva_e_descartada_nos_dois_pipes() {
        for (limit, redirection) in [(MAX_STDOUT, ""), (MAX_STDERR, ">&2")] {
            let mut command = Command::new("/bin/sh");
            command.args([
                "-c",
                &format!("/usr/bin/head -c {} /dev/zero {redirection}", limit + 1),
            ]);
            assert_eq!(
                process::execute(
                    command,
                    b"texto",
                    Instant::now() + Duration::from_secs(2),
                    &AtomicBool::new(false),
                ),
                Err(RunError::OutputLimit)
            );
        }
    }
}
