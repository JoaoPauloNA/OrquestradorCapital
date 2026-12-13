use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, open, openat, statat};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::{Context, ToolResult, required_text, state, tool_output};

const CONTAINS_SYMLINK: &str = "Links simbólicos não são permitidos.";
const OUTSIDE_ROOT: &str = "Repositório fora da raiz permitida.";
const INVALID_REPOSITORY: &str = "Repositório deve indicar uma pasta existente.";
const NO_DELIVERY: &str = "Entrega ainda não foi congelada neste ciclo.";
const GIT_FAILURE: &str = "Git não conseguiu inspecionar o repositório.";
const GIT_TIMEOUT: &str = "Git excedeu tempo de consulta.";
const MAX_GIT_OUTPUT: u64 = 32_000_000;
const MAX_CONFIG_SIZE: u64 = 2_000_000;

pub fn call(ctx: &Context, name: &str, args: &Value) -> Option<ToolResult> {
    let result = match name {
        "entrega_congelar" => freeze(ctx, args),
        "entrega_verificar" => verify_cycle(ctx, args),
        _ => return None,
    };
    Some(result.and_then(tool_output))
}

fn freeze(ctx: &Context, args: &Value) -> ToolResult {
    let cycle = state::cycle_id(required_text(args, "ciclo")?)?;
    let correlation = state::correlation_id(required_text(args, "correlacao")?)?;
    let repo = resolve_repository(ctx, required_text(args, "repositorio")?)?;
    let repo_name = repo
        .to_str()
        .ok_or("Caminho do repositório deve ser UTF-8.")?;

    state::change(
        ctx,
        &cycle,
        "LE",
        &correlation,
        "entrega_congelada",
        |state| {
            let deliveries = state["entregas"]
                .as_object_mut()
                .ok_or("Entregas do estado devem ser um objeto JSON.")?;
            if let Some(previous) = deliveries.get(&cycle)
                && previous["correlacao"] == correlation
            {
                if previous["repositorio"] != repo_name {
                    return Err(
                        "Correlação do manifesto já usada para outro repositório neste ciclo."
                            .into(),
                    );
                }
                return Ok(json!({ "manifesto": previous, "_sem_mutacao": true }));
            }
            let mut manifest = capture(&repo)?;
            manifest["ciclo"] = json!(cycle);
            manifest["correlacao"] = json!(correlation);
            deliveries.insert(cycle.clone(), manifest.clone());
            Ok(json!({ "manifesto": manifest }))
        },
    )
}

fn verify_cycle(ctx: &Context, args: &Value) -> ToolResult {
    let cycle = state::cycle_id(required_text(args, "ciclo")?)?;
    state::read(ctx, |state| verify(ctx, &state["entregas"][&cycle]))
}

pub(crate) fn verify(ctx: &Context, delivery: &Value) -> ToolResult {
    if !delivery.is_object() {
        return Err(NO_DELIVERY.into());
    }
    let repo = resolve_repository(ctx, required_text(delivery, "repositorio")?)?;
    compare(delivery, &capture(&repo)?)
}

fn resolve_repository(ctx: &Context, path: &str) -> Result<PathBuf, String> {
    let root = ctx
        .raiz_repositorios
        .canonicalize()
        .map_err(|e| format!("{}: {e}", ctx.raiz_repositorios.display()))?;
    if !root.is_dir() {
        return Err("Raiz de repositórios deve ser pasta existente.".into());
    }
    let path = Path::new(path);
    #[cfg(target_os = "macos")]
    // Rewrite only the system aliases before checking the path below the root.
    let macos_path = [
        ("/var", "/private/var"),
        ("/tmp", "/private/tmp"),
        ("/etc", "/private/etc"),
    ]
    .into_iter()
    .find_map(|(alias, canonical)| {
        path.strip_prefix(alias)
            .ok()
            .map(|suffix| Path::new(canonical).join(suffix))
    });
    #[cfg(target_os = "macos")]
    let path = macos_path.as_deref().unwrap_or(path);
    let input = root.join(path);
    let mut normalized = PathBuf::new();
    for component in input.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component),
        }
    }
    let relative = normalized.strip_prefix(&root).map_err(|_| OUTSIDE_ROOT)?;
    let mut current = root.clone();
    for part in relative.components() {
        current.push(part);
        let metadata = fs::symlink_metadata(&current).map_err(|e| io_error(&current, e))?;
        if metadata.is_symlink() {
            return Err(CONTAINS_SYMLINK.into());
        }
    }
    let repo = normalized
        .canonicalize()
        .map_err(|e| io_error(&normalized, e))?;
    if !repo.starts_with(&root) {
        return Err(OUTSIDE_ROOT.into());
    }
    if !repo.is_dir() {
        return Err(INVALID_REPOSITORY.into());
    }
    Ok(repo)
}

fn capture(repo: &Path) -> ToolResult {
    let root = open(
        repo,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map(File::from)
    .map_err(|e| io_error(repo, e))?;

    validate_git_metadata(repo, &root)?;
    let first = snapshot(repo, &root)?;
    validate_git_metadata(repo, &root)?;
    if first != snapshot(repo, &root)? {
        return Err(
            "Repositório mudou durante a captura; estabilize a entrega e tente novamente.".into(),
        );
    }
    let mut manifest = first;
    manifest["repositorio"] = json!(
        repo.to_str()
            .ok_or("Caminho do repositório deve ser UTF-8.")?
    );
    manifest["data"] = json!(state::now());
    Ok(manifest)
}

fn validate_git_metadata(repo: &Path, root: &File) -> Result<(), String> {
    let git_dir = repo.join(".git");
    if !fs::symlink_metadata(&git_dir).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(
            "Esperado repositório Git com .git local; worktrees não são suportadas.".into(),
        );
    }
    let mut dirs = vec![git_dir.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(&dir).map_err(|e| io_error(&dir, e))? {
            let entry = entry.map_err(|e| io_error(&dir, e))?;
            let kind = entry.file_type().map_err(|e| io_error(&entry.path(), e))?;
            if kind.is_symlink() {
                return Err("Metadados Git não podem conter links simbólicos.".into());
            }
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if !kind.is_file() {
                return Err("Arquivos de metadados Git devem ser regulares.".into());
            }
        }
    }
    let alternates = git_dir.join("objects/info/alternates");
    if fs::symlink_metadata(&alternates).is_ok_and(|metadata| metadata.len() > 0) {
        return Err("Git alternates externos não são suportados.".into());
    }
    if git_dir.join("commondir").exists() {
        return Err("Metadados Git compartilhados não são suportados.".into());
    }
    for name in [".git/config", ".git/config.worktree"] {
        let path = Path::new(name);
        let Some(config) = open_regular(root, path)? else {
            continue;
        };
        let mut bytes = Vec::new();
        config
            .take(MAX_CONFIG_SIZE + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| io_error(&repo.join(path), e))?;
        if bytes.len() as u64 > MAX_CONFIG_SIZE {
            return Err("Esperado arquivo regular de até 2 MB.".into());
        }
        let text = std::str::from_utf8(&bytes)
            .map_err(|e| format!("{}: {e}", repo.join(path).display()))?;
        if text.trim_start_matches('\u{feff}').lines().any(|line| {
            line.trim_start().strip_prefix('[').is_some_and(|rest| {
                let section = rest
                    .trim_start()
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .next()
                    .unwrap_or_default();
                ["include", "includeif", "filter"]
                    .iter()
                    .any(|restricted| section.eq_ignore_ascii_case(restricted))
            })
        }) {
            return Err(
                "Configuração Git com includes ou filtros externos não é suportada na captura segura."
                    .into(),
            );
        }
    }
    Ok(())
}

fn snapshot(repo: &Path, root: &File) -> ToolResult {
    let head = git(repo, &["rev-parse", "--verify", "HEAD"], true)?;
    let head = String::from_utf8_lossy(&head);
    let head = match head.trim() {
        "" => "SEM_HEAD",
        value => value,
    };
    let status = git(
        repo,
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--ignore-submodules=all",
        ],
        false,
    )?;
    let files = git(
        repo,
        &["ls-files", "-co", "--exclude-standard", "-z"],
        false,
    )?;
    let files = std::str::from_utf8(&files).map_err(|_| "Caminho Git deve ser UTF-8.")?;
    let mut names: Vec<_> = files.split('\0').filter(|name| !name.is_empty()).collect();
    names.sort_unstable_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names.dedup();
    let mut hashes = Map::new();
    for name in names {
        let path = Path::new(name);
        if path.components().any(
            |part| !matches!(part, Component::Normal(part) if !part.eq_ignore_ascii_case(".git")),
        ) {
            return Err("Caminho Git fora do repositório.".into());
        }
        if let Some(mut file) = open_regular(root, path)? {
            let mut hash = Sha256::new();
            io::copy(&mut file, &mut hash).map_err(|e| io_error(&repo.join(path), e))?;
            hashes.insert(name.to_string(), json!(format!("{:x}", hash.finalize())));
        }
    }
    Ok(json!({
        "head": head,
        "status_git": String::from_utf8_lossy(&status),
        "arquivos": hashes,
    }))
}

// Resolve each component relative to an opened directory so a replaced parent
// cannot redirect file hashing or configuration inspection through a symlink.
fn open_regular(root: &File, path: &Path) -> Result<Option<File>, String> {
    let mut parent = root;
    let mut opened: File;
    let mut parts = path.iter().peekable();
    while let Some(part) = parts.next() {
        let kind = match statat(parent, part, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => FileType::from_raw_mode(stat.st_mode),
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::NOTDIR) => return Ok(None),
            Err(e) => return Err(io_error(path, e)),
        };
        if kind == FileType::Symlink {
            return Err(CONTAINS_SYMLINK.into());
        }
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        if parts.peek().is_some() {
            if kind != FileType::Directory {
                return Ok(None);
            }
            opened = openat(parent, part, flags | OFlags::DIRECTORY, Mode::empty())
                .map(File::from)
                .map_err(|e| io_error(path, e))?;
            parent = &opened;
        } else {
            match kind {
                FileType::Directory => {
                    return Err(
                        "Submódulos/diretórios rastreados não são suportados; congele um repositório simples."
                            .into(),
                    );
                }
                FileType::RegularFile => {}
                _ => return Err("Arquivo Git deve ser regular.".into()),
            }
            let file = openat(parent, part, flags, Mode::empty())
                .map(File::from)
                .map_err(|e| io_error(path, e))?;
            if !file.metadata().map_err(|e| io_error(path, e))?.is_file() {
                return Err("Arquivo Git deve ser regular.".into());
            }
            return Ok(Some(file));
        }
    }
    Ok(None)
}

fn compare(before: &Value, after: &Value) -> ToolResult {
    let before_files = before["arquivos"]
        .as_object()
        .ok_or("Arquivos do manifesto devem ser um objeto JSON.")?;
    let after_files = after["arquivos"]
        .as_object()
        .ok_or("Arquivos do manifesto devem ser um objeto JSON.")?;
    let mut names: Vec<_> = before_files.keys().chain(after_files.keys()).collect();
    names.sort_unstable_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names.dedup();

    let mut changes = Vec::new();
    for name in names {
        let kind = match (before_files.get(name), after_files.get(name)) {
            (None, Some(_)) => "adicionado",
            (Some(_), None) => "removido",
            (Some(a), Some(b)) if a != b => "alterado",
            _ => continue,
        };
        changes.push(json!({ "arquivo": name, "tipo": kind }));
    }
    for (key, label) in [("head", "HEAD"), ("status_git", "status_git")] {
        if before[key] != after[key] {
            changes.push(json!({ "metadado": label, "tipo": "alterado" }));
        }
    }
    Ok(json!({
        "intacta": changes.is_empty(),
        "mudancas": changes,
        "head_atual": after["head"],
        "quantidade_arquivos": after_files.len(),
    }))
}

fn git(repo: &Path, args: &[&str], tolerate_missing_head: bool) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command
        .args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.excludesFile=/dev/null",
            "-c",
            "core.attributesFile=/dev/null",
            "-c",
            "core.bare=false",
        ])
        .arg("--git-dir")
        .arg(repo.join(".git"))
        .arg("--work-tree")
        .arg(repo)
        .arg("-C")
        .arg(repo)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, _) in env::vars_os() {
        if name.as_encoded_bytes().starts_with(b"GIT_") {
            command.env_remove(name);
        }
    }
    command
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "")
        .env("GIT_TERMINAL_PROMPT", "0");

    let mut child = command.spawn().map_err(|e| format!("{GIT_FAILURE} {e}"))?;
    let stdout = child.stdout.take().expect("stdout configurado como pipe");
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let output = stdout
            .take(MAX_GIT_OUTPUT + 1)
            .read_to_end(&mut bytes)
            .map(|_| bytes);
        let _ = sender.send(output);
    });

    let output = (|| {
        let deadline = Instant::now() + Duration::from_secs(60);
        let bytes = receiver
            .recv_timeout(Duration::from_secs(60))
            .map_err(|_| GIT_TIMEOUT.to_string())?
            .map_err(|e| format!("{GIT_FAILURE} {e}"))?;
        if bytes.len() as u64 > MAX_GIT_OUTPUT {
            return Err("Git excedeu o limite de saída da consulta.".into());
        }

        loop {
            if let Some(status) = child.try_wait().map_err(|e| format!("{GIT_FAILURE} {e}"))? {
                return match (status.success(), tolerate_missing_head) {
                    (true, _) => Ok(bytes),
                    (false, true) => Ok(Vec::new()),
                    (false, false) => Err(GIT_FAILURE.into()),
                };
            }
            if Instant::now() >= deadline {
                return Err(GIT_TIMEOUT.into());
            }
            thread::sleep(Duration::from_millis(5));
        }
    })();
    if output.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    output
}

fn io_error(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn setup() -> (TempDir, Context, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let flow = base.join("fluxo");
        let repos = base.join("repositorios");
        let repo = repos.join("projeto");
        fs::create_dir(&flow).unwrap();
        fs::create_dir_all(&repo).unwrap();
        run_git(&repo, &["init", "-q"]);
        (
            temp,
            Context {
                pasta: flow,
                raiz_repositorios: repos,
                modelos: None,
                perfil_padrao: None,
            },
            repo,
        )
    }

    fn run_git(repo: &Path, args: &[&str]) {
        let result = Command::new("git")
            .current_dir(repo)
            .env_clear()
            .env("PATH", env::var_os("PATH").unwrap())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn resolves_macos_system_aliases_to_the_same_repository() {
        let tmp = tempfile::tempdir_in("/tmp").unwrap();
        let var = tempfile::tempdir_in("/var/tmp").unwrap();
        let tmp_repo = tmp.path().join("projeto");
        let var_repo = var.path().join("projeto");
        fs::create_dir(&tmp_repo).unwrap();
        fs::create_dir(&var_repo).unwrap();
        let mut ctx = Context {
            pasta: tmp.path().to_path_buf(),
            raiz_repositorios: PathBuf::new(),
            modelos: None,
            perfil_padrao: None,
        };
        for (alias_root, alias_repo, canonical_prefix) in [
            (tmp.path(), tmp_repo.as_path(), "/private/tmp"),
            (var.path(), var_repo.as_path(), "/private/var/tmp"),
            (Path::new("/etc"), Path::new("/etc"), "/private/etc"),
        ] {
            let canonical_root = alias_root.canonicalize().unwrap();
            assert!(canonical_root.starts_with(canonical_prefix));
            let canonical_repo = alias_repo.canonicalize().unwrap();
            assert_ne!(alias_repo, canonical_repo.as_path());
            for root in [alias_root, canonical_root.as_path()] {
                ctx.raiz_repositorios = root.to_path_buf();
                for path in [alias_repo, canonical_repo.as_path()] {
                    assert_eq!(
                        resolve_repository(&ctx, path.to_str().unwrap()).unwrap(),
                        canonical_repo
                    );
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rejects_escapes_and_other_symlinks_with_macos_system_aliases() {
        let temp = tempfile::tempdir_in("/tmp").unwrap();
        let root = temp.path().join("repositorios");
        let repo = root.join("projeto");
        fs::create_dir_all(&repo).unwrap();
        symlink(&repo, root.join("atalho")).unwrap();
        symlink(&root, temp.path().join("alias")).unwrap();
        let ctx = Context {
            pasta: temp.path().to_path_buf(),
            raiz_repositorios: root.clone(),
            modelos: None,
            perfil_padrao: None,
        };
        for (path, error) in [
            (root.join("atalho"), CONTAINS_SYMLINK),
            (temp.path().join("alias/projeto"), OUTSIDE_ROOT),
            (root.join(".."), OUTSIDE_ROOT),
        ] {
            assert_eq!(
                resolve_repository(&ctx, path.to_str().unwrap()).unwrap_err(),
                error
            );
        }
    }

    #[test]
    fn captures_tracked_and_unignored_working_files() {
        let (_temp, ctx, repo) = setup();
        fs::write(repo.join(".gitignore"), "*.ignorado\n").unwrap();
        fs::write(repo.join("rastreado.ignorado"), "abc").unwrap();
        run_git(&repo, &["add", "-f", "rastreado.ignorado"]);
        fs::write(repo.join("descartado.ignorado"), "ignore").unwrap();
        fs::write(repo.join("a\nb"), "local").unwrap();
        let resolved = resolve_repository(&ctx, "projeto").unwrap();
        let manifest = capture(&resolved).unwrap();
        let hashes = manifest["arquivos"].as_object().unwrap();
        assert_eq!(manifest["head"], "SEM_HEAD");
        assert_eq!(manifest["repositorio"], repo.to_str().unwrap());
        assert_eq!(hashes.len(), 3);
        assert_eq!(
            hashes["rastreado.ignorado"],
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(hashes.contains_key("a\nb"));
        assert!(
            manifest["status_git"]
                .as_str()
                .unwrap()
                .contains("?? a\nb\0")
        );
    }

    #[test]
    fn verifies_persisted_cycle_and_reuses_correlation() {
        let (_temp, ctx, repo) = setup();
        fs::write(repo.join("alterado"), "antes").unwrap();
        fs::write(repo.join("removido"), "antes").unwrap();
        let args = json!({
            "ciclo": "1",
            "correlacao": "captura-a",
            "repositorio": "projeto"
        });
        let first = freeze(&ctx, &args).unwrap();
        let verify_args = json!({ "ciclo": "1-2" });
        assert_eq!(verify_cycle(&ctx, &verify_args).unwrap()["intacta"], true);

        fs::write(repo.join("alterado"), "depois").unwrap();
        fs::remove_file(repo.join("removido")).unwrap();
        fs::write(repo.join("adicionado"), "agora").unwrap();
        let repeated = freeze(&ctx, &args).unwrap();
        assert_eq!(first["manifesto"], repeated["manifesto"]);
        assert_eq!(
            verify_cycle(&ctx, &verify_args).unwrap(),
            json!({
                "intacta": false,
                "mudancas": [
                    {"arquivo": "adicionado", "tipo": "adicionado"},
                    {"arquivo": "alterado", "tipo": "alterado"},
                    {"arquivo": "removido", "tipo": "removido"},
                    {"metadado": "status_git", "tipo": "alterado"}
                ],
                "head_atual": "SEM_HEAD",
                "quantidade_arquivos": 2
            })
        );

        let other = ctx.raiz_repositorios.join("outro");
        fs::create_dir(&other).unwrap();
        let mut other_args = args.clone();
        other_args["repositorio"] = json!("outro");
        assert_eq!(
            freeze(&ctx, &other_args).unwrap_err(),
            "Correlação do manifesto já usada para outro repositório neste ciclo."
        );
    }

    #[test]
    fn rejects_unsafe_repository_layout_and_config() {
        let (_temp, ctx, repo) = setup();
        symlink(&repo, ctx.raiz_repositorios.join("atalho")).unwrap();
        assert_eq!(
            resolve_repository(&ctx, "atalho").unwrap_err(),
            CONTAINS_SYMLINK
        );
        assert_eq!(
            resolve_repository(&ctx, "../fluxo").unwrap_err(),
            OUTSIDE_ROOT
        );
        let link = repo.join("atalho");
        symlink(&ctx.pasta, &link).unwrap();
        assert_eq!(capture(&repo).unwrap_err(), CONTAINS_SYMLINK);
        fs::remove_file(link).unwrap();

        let alternates = repo.join(".git/objects/info/alternates");
        fs::write(&alternates, "/outro/repositorio").unwrap();
        assert_eq!(
            capture(&repo).unwrap_err(),
            "Git alternates externos não são suportados."
        );
        fs::remove_file(alternates).unwrap();

        let config = repo.join(".git/config");
        fs::write(
            &config,
            "\u{feff}[CoRe]\n\trepositoryformatversion = 0\n[FiLtEr \"a\"]\n\tclean = false\n",
        )
        .unwrap();
        assert_eq!(
            capture(&repo).unwrap_err(),
            "Configuração Git com includes ou filtros externos não é suportada na captura segura."
        );
    }

    #[test]
    fn reports_head_as_a_metadata_change() {
        let before = json!({"arquivos": {}, "head": "primeiro", "status_git": ""});
        let after = json!({"arquivos": {}, "head": "segundo", "status_git": ""});
        let comparison = compare(&before, &after).unwrap();
        assert_eq!(comparison["intacta"], false);
        assert_eq!(comparison["head_atual"], "segundo");
        assert_eq!(
            comparison["mudancas"],
            json!([{"metadado": "HEAD", "tipo": "alterado"}])
        );
    }
}
