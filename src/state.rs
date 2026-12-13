use crate::{Context, IO_ERROR, ToolResult, required_text, validation};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use rustix::fs::{self, AtFlags, FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const INVALID_STATE: &str =
    "Estado persistente inválido; restaure uma cópia íntegra. Nenhum contador foi reiniciado.";
const INVALID_LOG: &str = "Histórico de eventos inválido; restaure uma cópia íntegra.";
const DIVERGENT_LOG: &str =
    "Sequência do histórico divergente do estado; restaure uma cópia íntegra.";
const STATE: &str = "estado.json";
const HISTORY: &str = "eventos.jsonl";
static LOCAL_LOCK: Mutex<()> = Mutex::new(());
static TEMP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

pub(crate) fn number(id: &str) -> Option<&str> {
    let end = id.bytes().take_while(u8::is_ascii_digit).count();
    if end == 0 {
        return None;
    }
    let digits = &id[..end];
    Some(digits.trim_start_matches('0'))
        .filter(|n| !n.is_empty())
        .or(Some("0"))
}

pub(crate) fn cycle_id(id: &str) -> Result<String, String> {
    if !identifier(id, 120, false) {
        return Err("Ciclo deve ser identificador simples de até 120 caracteres.".into());
    }
    Ok(number(id).unwrap_or(id).into())
}

pub(crate) fn correlation_id(id: &str) -> Result<String, String> {
    if !identifier(id, 160, true) {
        return Err("Correlação deve ser identificador simples de até 160 caracteres.".into());
    }
    Ok(id.into())
}

fn identifier(id: &str, len: usize, allow_colon: bool) -> bool {
    id.len() <= len
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b) || (allow_colon && b == b':'))
}

pub(crate) fn empty_counter() -> Value {
    json!({"le_inicios": 0, "le_correcoes": 0, "qa1": 0, "qa2": 0})
}

pub(crate) fn open_directory(path: &Path) -> Result<File, String> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let flow = fs::open(path, flags, Mode::empty()).map_err(|_| IO_ERROR)?;
    match fs::mkdirat(&flow, ".orquestrador", Mode::RWXU) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(_) => return Err(IO_ERROR.into()),
    }
    fs::openat(&flow, ".orquestrador", flags, Mode::empty())
        .map(File::from)
        .map_err(|error| {
            if error == Errno::LOOP || error == Errno::NOTDIR {
                "A pasta interna .orquestrador deve ser um diretório regular sem links simbólicos."
                    .into()
            } else {
                IO_ERROR.into()
            }
        })
}

fn open_file(dir: &File, filename: &str, flags: OFlags) -> Result<Option<File>, String> {
    let fd = match fs::openat(
        dir,
        filename,
        flags | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    ) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(None),
        Err(Errno::LOOP) => return Err("Links simbólicos não são permitidos.".into()),
        Err(_) => return Err(IO_ERROR.into()),
    };
    let file = File::from(fd);
    let metadata = file.metadata().map_err(|_| IO_ERROR)?;
    use std::os::unix::fs::MetadataExt;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err("Arquivo interno de estado deve ser regular.".into());
    }
    Ok(Some(file))
}

fn load(dir: &File) -> ToolResult {
    let Some(file) = open_file(dir, STATE, OFlags::RDONLY)? else {
        let log = open_file(dir, HISTORY, OFlags::RDONLY)?;
        if let Some(log) = log
            && log.metadata().map_err(|_| IO_ERROR)?.len() > 0
        {
            return Err("Estado ausente com histórico existente; restaure uma cópia íntegra. Contadores não foram reiniciados.".into());
        }
        return Ok(
            json!({"versao": 1, "sequencia": 0, "ciclos": {}, "reservas": {}, "entregas": {}}),
        );
    };
    let state: Value = serde_json::from_reader(BufReader::new(file)).map_err(|_| INVALID_STATE)?;
    let seq = state["sequencia"]
        .as_i64()
        .filter(|n| *n >= 0)
        .ok_or(INVALID_STATE)?;
    if state["versao"] != 1
        || (seq > 0 && state["evento_pendente"]["sequencia"] != seq)
        || ["reservas", "ciclos", "entregas"]
            .iter()
            .any(|key| !state[key].is_object())
    {
        return Err(INVALID_STATE.into());
    }
    for counters in state["ciclos"].as_object().unwrap().values() {
        for key in ["le_inicios", "le_correcoes", "qa1", "qa2"] {
            if counters[key].as_i64().is_none_or(|n| n < 0) {
                return Err(INVALID_STATE.into());
            }
        }
    }
    for reservation in state["reservas"].as_object().unwrap().values() {
        if reservation["ativa"].as_bool().is_none()
            || reservation["ciclo"].as_str().is_none()
            || reservation["papel"].as_str().is_none()
        {
            return Err(INVALID_STATE.into());
        }
    }
    Ok(state)
}

fn save(dir: &File, state: &Value) -> Result<(), String> {
    let timestamp = Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let suffix = TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = format!("estado-{}-{timestamp}-{suffix}.tmp", std::process::id());
    let mut file =
        open_file(dir, &temp, OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL)?.ok_or(IO_ERROR)?;
    let result = (|| {
        serde_json::to_writer(&mut file, state).map_err(|_| IO_ERROR)?;
        file.sync_all().map_err(|_| IO_ERROR)?;
        fs::renameat(dir, &temp, dir, STATE).map_err(|_| IO_ERROR)?;
        dir.sync_all().map_err(|_| IO_ERROR)
    })();
    if result.is_err() {
        let _ = fs::unlinkat(dir, &temp, AtFlags::empty());
    }
    result.map_err(String::from)
}

fn repair_event(dir: &File, state: &Value) -> Result<(), String> {
    let pending = &state["evento_pendente"];
    let Some(seq) = pending["sequencia"].as_i64() else {
        if let Some(log) = open_file(dir, HISTORY, OFlags::RDONLY)?
            && log.metadata().map_err(|_| IO_ERROR)?.len() > 0
        {
            return Err(DIVERGENT_LOG.into());
        }
        return Ok(());
    };
    let mut last_sequence: i64 = 0;
    let mut needs_newline = false;
    let mut log = open_file(dir, HISTORY, OFlags::RDWR)?;
    if let Some(file) = log.as_mut() {
        let mut reader = BufReader::new(file);
        let mut line = Vec::new();
        let mut offset = 0;
        loop {
            line.clear();
            if reader.read_until(b'\n', &mut line).map_err(|_| IO_ERROR)? == 0 {
                break;
            }
            needs_newline = !line.ends_with(b"\n");
            if let Ok(event) = serde_json::from_slice::<Value>(&line) {
                let number = event["sequencia"].as_i64().ok_or(INVALID_LOG)?;
                if Some(number) != last_sequence.checked_add(1)
                    || (number == seq && event != *pending)
                {
                    return Err(DIVERGENT_LOG.into());
                }
                last_sequence = number;
            } else if line.iter().any(|byte| !byte.is_ascii_whitespace()) {
                if needs_newline && last_sequence == seq - 1 {
                    // A crash can interrupt the final append. The durable state still has the event.
                    reader.get_mut().set_len(offset).map_err(|_| IO_ERROR)?;
                    needs_newline = false;
                    break;
                }
                return Err(INVALID_LOG.into());
            }
            offset += line.len() as u64;
        }
    }
    if last_sequence == seq && !needs_newline {
        return Ok(());
    }
    if last_sequence != seq && last_sequence != seq - 1 {
        return Err(DIVERGENT_LOG.into());
    }
    let mut log = match log {
        Some(log) => log,
        None => open_file(dir, HISTORY, OFlags::RDWR | OFlags::CREATE | OFlags::EXCL)?
            .ok_or(IO_ERROR)?,
    };
    log.seek(SeekFrom::End(0)).map_err(|_| IO_ERROR)?;
    if needs_newline {
        log.write_all(b"\n").map_err(|_| IO_ERROR)?;
    }
    if last_sequence != seq {
        let mut line = serde_json::to_vec(pending).map_err(|_| IO_ERROR)?;
        line.push(b'\n');
        log.write_all(&line).map_err(|_| IO_ERROR)?;
    }
    log.sync_all().map_err(|_| IO_ERROR)?;
    dir.sync_all().map_err(|_| IO_ERROR.into())
}

fn transaction(ctx: &Context, action: impl FnOnce(&File, &mut Value) -> ToolResult) -> ToolResult {
    let _local = LOCAL_LOCK.lock().map_err(|_| IO_ERROR)?;
    let dir = open_directory(&ctx.pasta)?;
    let lock = open_file(&dir, "estado.lock", OFlags::WRONLY | OFlags::CREATE)?.ok_or(IO_ERROR)?;
    // Java's FileChannel uses a POSIX record lock on the same file.
    loop {
        match fs::fcntl_lock(&lock, FlockOperation::LockExclusive) {
            Ok(()) => break,
            Err(Errno::INTR) => continue,
            Err(_) => return Err(IO_ERROR.into()),
        }
    }
    let mut state = load(&dir)?;
    repair_event(&dir, &state)?;
    action(&dir, &mut state)
}

pub(crate) fn read(ctx: &Context, action: impl FnOnce(&Value) -> ToolResult) -> ToolResult {
    transaction(ctx, |_, state| action(state))
}

pub(crate) fn change(
    ctx: &Context,
    cycle: &str,
    role: &str,
    correlation: &str,
    kind: &str,
    action: impl FnOnce(&mut Value) -> ToolResult,
) -> ToolResult {
    transaction(ctx, |dir, state| {
        update(dir, state, correlation, kind, action, |_| Ok((cycle, role)))
    })
}

fn update<'a>(
    dir: &File,
    state: &mut Value,
    correlation: &str,
    kind: &str,
    action: impl FnOnce(&mut Value) -> ToolResult,
    identity: impl FnOnce(&Value) -> Result<(&'a str, &'a str), String>,
) -> ToolResult {
    let mut result = action(state)?;
    let Some(result_map) = result.as_object_mut() else {
        return Err(IO_ERROR.into());
    };
    if result_map.shift_remove("_sem_mutacao") == Some(Value::Bool(true)) {
        return Ok(result);
    }
    let (cycle, role) = identity(state)?;
    let seq = state["sequencia"]
        .as_i64()
        .unwrap()
        .checked_add(1)
        .ok_or(INVALID_STATE)?;
    let mut event = json!({
        "sequencia": seq, "data": now(), "ciclo": cycle, "papel": role,
        "correlacao": correlation, "tipo": kind
    });
    if let Some(reason) = result["motivo"].as_str() {
        event["motivo"] = json!(reason);
    }
    state["sequencia"] = json!(seq);
    state["evento_pendente"] = event;
    save(dir, state)?;
    repair_event(dir, state)?;
    Ok(result)
}

pub(crate) fn reserve(ctx: &Context, args: &Value) -> ToolResult {
    reserve_inner(ctx, args, None)
}
pub(crate) fn reserve_inner(ctx: &Context, args: &Value, managed: Option<&str>) -> ToolResult {
    let cycle = cycle_id(required_text(args, "ciclo")?)?;
    let role = required_text(args, "papel")?;
    let brief = required_text(args, "brief")?;
    let correlation = correlation_id(required_text(args, "correlacao")?)?;
    if !(brief.starts_with("BRIEF-") && brief.len() > 9 && brief.ends_with(".md"))
        || brief.contains(['/', '\\'])
    {
        return Err("Nome fora do padrão BRIEF-*.md na pasta do fluxo.".into());
    }
    let path = ctx.pasta.join(brief);
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err("Links simbólicos não são permitidos.".into());
        }
        Ok(metadata) if metadata.is_file() => {}
        _ => return Err("Documento não encontrado na pasta do fluxo.".into()),
    }
    validate_role(&cycle, role, brief)?;
    let profile = validation::profile(ctx)?;
    let limits = validation::limits(&profile)?;
    change(
        ctx,
        &cycle,
        role,
        &correlation,
        "delegado_reservado",
        |state| {
            let reservations = state["reservas"].as_object().unwrap();
            if let Some(existing) = reservations.get(&correlation) {
                if managed.is_some() || existing.get("execucao_id").is_some() {
                    return Err("Correlação já utilizada. Consulte a execução original.".into());
                }
                if existing["ciclo"] != cycle
                    || existing["papel"] != role
                    || existing["brief"] != brief
                {
                    return Err("Correlação já usada para outro ciclo, papel ou brief.".into());
                }
                return Ok(json!({"reserva": existing, "_sem_mutacao": true}));
            }
            validation::check_reservation(ctx, brief, &profile)?;
            let active = reservations.values().filter(|r| r["ativa"] == true);
            if active.clone().any(|r| r["ciclo"] == cycle) {
                return Err("Já existe delegado ativo no ciclo; libere-o ou recupere a reserva órfã com motivo.".into());
            }
            if active.count() as u64 >= limits["delegados_simultaneos"].as_u64().unwrap() {
                return Err("Limite global de delegados simultâneos esgotado.".into());
            }
            let counters = state["ciclos"]
                .as_object_mut()
                .unwrap()
                .entry(&cycle)
                .or_insert_with(empty_counter);
            let le_starts = counters["le_inicios"].as_i64().unwrap();
            let limit = match role {
                "LE" if le_starts > 0 => Some(("le_correcoes", "correcoes_le")),
                "QA1" => Some(("qa1", "rodadas_qa1")),
                "QA2" => Some(("qa2", "analises_qa2")),
                _ => None,
            };
            if let Some((key, limit_key)) = limit {
                let used = counters[key].as_i64().unwrap();
                let max = limits[limit_key].as_i64().unwrap();
                if used >= max {
                    return Err(format!(
                        "Limite de {key} esgotado: {used}/{max}; tentativas consumidas não são reiniciadas."
                    ));
                }
                counters[key] = json!(used + 1);
            }
            if role == "LE" {
                counters["le_inicios"] = json!(le_starts.checked_add(1).ok_or(INVALID_STATE)?);
            }
            let mut reservation = json!({
                "ciclo": cycle, "papel": role, "brief": brief, "correlacao": correlation,
                "horario": now(), "ativa": true, "prazo_segundos": limits["reserva_prazo_segundos"]
            });
            if let Some(id) = managed {
                reservation["execucao_id"] = json!(id);
            }
            if let Some(pid) = args.get("pid") {
                reservation["pid"] = pid.clone();
            }
            state["reservas"][&correlation] = reservation.clone();
            Ok(json!({"reserva": reservation}))
        },
    )
}

pub(crate) fn release(ctx: &Context, args: &Value) -> ToolResult {
    release_inner(ctx, args, None)
}
pub(crate) fn release_inner(ctx: &Context, args: &Value, managed: Option<&str>) -> ToolResult {
    let correlation = correlation_id(required_text(args, "correlacao")?)?;
    let reason = required_text(args, "motivo")?;
    if reason.encode_utf16().count() > 1000 {
        return Err("Informe motivo não vazio com até 1000 caracteres.".into());
    }
    let recover = args["recuperar"] == true;
    let kind = if recover {
        "reserva_recuperada"
    } else {
        "delegado_liberado"
    };
    transaction(ctx, |dir, state| {
        let found = state["reservas"]
            .get(&correlation)
            .ok_or("Reserva não encontrada.")?;
        let cycle = found["ciclo"].as_str().ok_or(INVALID_STATE)?.to_owned();
        let role = found["papel"].as_str().ok_or(INVALID_STATE)?.to_owned();
        update(
            dir,
            state,
            &correlation,
            kind,
            |state| {
                let reservation = &mut state["reservas"][&correlation];
                if reservation["execucao_id"].as_str() != managed {
                    return Err("Reserva controlada pela execução. Use agente_cancelar ou consulte o andamento.".into());
                }
                if reservation["ativa"] != true {
                    return Ok(
                        json!({"reserva": reservation, "motivo": reason, "_sem_mutacao": true}),
                    );
                }
                if recover && !orphaned(reservation) {
                    return Err("Reserva ainda pertence a processo vivo e não venceu; recuperação recusada.".into());
                }
                reservation["ativa"] = json!(false);
                reservation["liberado_em"] = json!(now());
                reservation["motivo"] = json!(reason);
                reservation["recuperada"] = json!(recover);
                Ok(json!({"reserva": reservation, "motivo": reason}))
            },
            |_| Ok((&cycle, &role)),
        )
    })
}

pub(crate) fn orphaned(reservation: &Value) -> bool {
    if let Some(pid) = reservation["pid"].as_i64() {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return true;
        };
        // Signal 0 only checks whether the PID exists.
        if pid > 0
            && unsafe { libc::kill(pid, 0) } == -1
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        {
            return true;
        }
    }
    let expiry = reservation["prazo_segundos"]
        .as_i64()
        .filter(|seconds| *seconds > 0)
        .and_then(TimeDelta::try_seconds);
    let began = reservation["horario"]
        .as_str()
        .and_then(|stamp| DateTime::parse_from_rfc3339(stamp).ok());
    expiry
        .zip(began)
        .and_then(|(expiry, began)| began.checked_add_signed(expiry))
        .is_some_and(|deadline| Utc::now() > deadline)
}

pub(crate) fn validate_role(cycle: &str, role: &str, brief: &str) -> Result<(), String> {
    let prefix = match role {
        "LE" => "BRIEF-CP-",
        "SA" => "BRIEF-SA-",
        "QA1" => "BRIEF-QA1-",
        "QA2" => "BRIEF-QA2-",
        _ => return Err("Papel deve ser LE, SA, QA1 ou QA2.".into()),
    };
    let brief_id = brief
        .strip_prefix(prefix)
        .and_then(|id| id.strip_suffix(".md"))
        .ok_or("Brief não corresponde ao papel reservado.")?;
    if let Some(n) = number(brief_id)
        && n != cycle
    {
        return Err("Brief pertence a outro número de ciclo.".into());
    }
    Ok(())
}
