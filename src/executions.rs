use crate::panel_profile::{Candidate, Preview as ProfilePreview, Profile};
use crate::{Context, IO_ERROR, panel_files, runner, state, validation};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use rustix::fs::{self, FlockOperation, Mode, OFlags};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_TASK_BYTES: usize = 64 * 1024;
const MAX_RUNNING: u64 = 16;
const MAX_SECONDS: u64 = 3600;
const CONFIRMATION_LIFETIME: Duration = Duration::from_secs(300);
const MAX_CONFIRMATIONS: usize = 128;
const PAGE_SIZE: usize = 50;
const ACTIVE: &str = "estado IN ('pendente','executando','cancelando')";
const UNAVAILABLE: &str = "A confirmação expirou ou é inválida. Prepare a execução novamente.";
const COLUMNS: &str = "id,papel,candidato,estado,criada_em,iniciada_em,finalizada_em,duracao_ms,\
    erro,erro_codigo,tokens_entrada,tokens_entrada_cache,tokens_saida,custo_usd";

pub(crate) enum Error {
    Invalid(String),
    Internal,
    NotFound,
    Conflict(&'static str),
}

pub(crate) type Result<T> = std::result::Result<T, Error>;

fn db<T>(value: rusqlite::Result<T>) -> Result<T> {
    value.map_err(|_| Error::Internal)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preview {
    papel: String,
    candidato_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Submit {
    confirmacao: String,
    tarefa: String,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Page {
    antes: Option<String>,
}

#[derive(Serialize)]
struct Execution {
    id: String,
    papel: String,
    candidato: Candidate,
    estado: String,
    criada_em: String,
    iniciada_em: Option<String>,
    finalizada_em: Option<String>,
    duracao_ms: Option<u64>,
    erro: Option<String>,
    erro_codigo: Option<String>,
    tokens_entrada: Option<u64>,
    tokens_entrada_cache: Option<u64>,
    tokens_saida: Option<u64>,
    custo_usd: Option<f64>,
}

impl Execution {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let candidate: String = row.get(2)?;
        let candidato = serde_json::from_str(&candidate).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                2,
                rusqlite::types::Type::Text,
                Box::new(error),
            )
        })?;
        Ok(Self {
            id: row.get(0)?,
            papel: row.get(1)?,
            candidato,
            estado: row.get(3)?,
            criada_em: row.get(4)?,
            iniciada_em: row.get(5)?,
            finalizada_em: row.get(6)?,
            duracao_ms: row.get(7)?,
            erro: row.get(8)?,
            erro_codigo: row.get(9)?,
            tokens_entrada: row.get(10)?,
            tokens_entrada_cache: row.get(11)?,
            tokens_saida: row.get(12)?,
            custo_usd: row.get(13)?,
        })
    }
}

struct Confirmation {
    created: Instant,
    role: String,
    candidate: Candidate,
}

#[derive(Default)]
struct Work {
    closing: bool,
    confirmations: HashMap<String, Confirmation>,
    running: HashMap<String, Arc<AtomicBool>>,
}

pub(crate) struct Executions {
    ctx: Arc<Context>,
    work: Mutex<Work>,
    _lock: File,
}

fn exclusive_panel(ctx: &Context) -> std::result::Result<File, String> {
    let dir = state::open_directory(&ctx.pasta)?;
    let file = File::from(
        fs::openat(
            &dir,
            "painel.lock",
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
            Mode::RUSR | Mode::WUSR,
        )
        .map_err(|_| IO_ERROR)?,
    );
    let metadata = file.metadata().map_err(|_| IO_ERROR)?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(IO_ERROR.into());
    }
    fs::flock(&file, FlockOperation::NonBlockingLockExclusive).map_err(|error| {
        if error == Errno::WOULDBLOCK {
            "Já existe um painel aberto para esta pasta do fluxo."
        } else {
            IO_ERROR
        }
    })?;
    Ok(file)
}

impl Executions {
    pub(crate) fn database(ctx: &Context) -> std::result::Result<Connection, String> {
        let conn = panel_files::initialize(ctx)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS execucoes (
                id TEXT NOT NULL UNIQUE,
                confirmacao_hash TEXT NOT NULL UNIQUE,
                papel TEXT NOT NULL,
                candidato TEXT NOT NULL,
                estado TEXT NOT NULL CHECK(estado IN (
                    'pendente','executando','cancelando','concluida','falhou','cancelada','interrompida'
                )),
                criada_em TEXT NOT NULL,
                iniciada_em TEXT,
                finalizada_em TEXT,
                duracao_ms INTEGER,
                resultado TEXT,
                erro TEXT,
                erro_codigo TEXT,
                tokens_entrada INTEGER,
                tokens_entrada_cache INTEGER,
                tokens_saida INTEGER,
                custo_usd REAL
            );
            CREATE INDEX IF NOT EXISTS execucoes_estado ON execucoes(estado);
            CREATE TABLE IF NOT EXISTS delegacoes (
                id TEXT PRIMARY KEY, correlacao TEXT NOT NULL UNIQUE, ciclo TEXT NOT NULL,
                brief TEXT NOT NULL, hash_brief TEXT NOT NULL, liberada INTEGER NOT NULL DEFAULT 0
            );",
        )
        .map_err(|_| panel_files::DATABASE_ERROR)?;

        crate::visual::initialize(&conn).map_err(|_| panel_files::DATABASE_ERROR)?;
        Ok(conn)
    }

    pub(crate) fn open(ctx: Arc<Context>) -> std::result::Result<Arc<Self>, String> {
        let lock = exclusive_panel(&ctx)?;
        let conn = Self::database(&ctx)?;
        crate::delegation::recover(&ctx, &conn)?;
        conn.execute(
            &format!(
                "UPDATE execucoes SET estado='interrompida', finalizada_em=?1,
                 erro='O painel foi fechado durante a execução.', erro_codigo='panel_restarted'
                 WHERE {ACTIVE} AND id NOT IN (SELECT id FROM delegacoes)"
            ),
            [state::now()],
        )
        .map_err(|_| panel_files::DATABASE_ERROR)?;
        Ok(Arc::new(Self {
            ctx,
            work: Mutex::new(Work::default()),
            _lock: lock,
        }))
    }

    fn connection(&self) -> Result<Connection> {
        panel_files::store(&self.ctx).map_err(|_| Error::Internal)
    }

    pub(crate) fn preview(&self, request: Preview, catalog: &Value) -> Result<Value> {
        let profile = panel_files::load(&self.ctx).map_err(Error::Invalid)?;
        let Preview {
            papel,
            candidato_id,
        } = request;
        let (candidate, motivo, avisos) = if let Some(id) = candidato_id {
            let (candidate, warnings) = chosen(&profile, &papel, &id, catalog)?;
            (
                candidate.clone(),
                json!("Candidato escolhido explicitamente."),
                json!(warnings),
            )
        } else {
            let preview = ProfilePreview {
                perfil: profile,
                papel: papel.clone(),
                amostra: None,
            }
            .run(catalog)
            .map_err(Error::Invalid)?;
            if preview["candidato"].is_null() {
                return Err(Error::Invalid(
                    preview["motivo"].as_str().unwrap_or_default().into(),
                ));
            }
            let candidate = serde_json::from_value(preview["candidato"].clone())
                .map_err(|_| Error::Internal)?;
            (
                candidate,
                preview["motivo"].clone(),
                preview["avisos"].clone(),
            )
        };
        supports(&candidate)?;
        let token = panel_files::random_id().map_err(|_| Error::Internal)?;
        {
            let mut work = self.work.lock().map_err(|_| Error::Internal)?;
            if work.closing {
                return Err(Error::Conflict("O painel está encerrando."));
            }
            work.confirmations
                .retain(|_, entry| entry.created.elapsed() < CONFIRMATION_LIFETIME);
            if work.confirmations.len() >= MAX_CONFIRMATIONS {
                return Err(Error::Conflict(
                    "Há muitas confirmações abertas. Aguarde a expiração das anteriores.",
                ));
            }
            work.confirmations.insert(
                token_hash(&token),
                Confirmation {
                    created: Instant::now(),
                    role: papel.clone(),
                    candidate: candidate.clone(),
                },
            );
        }
        Ok(
            json!({"papel": papel, "candidato": candidate, "motivo": motivo, "avisos": avisos, "confirmacao": token}),
        )
    }

    pub(crate) fn submit(self: &Arc<Self>, request: Submit, catalog: &Value) -> Result<Value> {
        if !valid_id(&request.confirmacao) {
            return Err(Error::Invalid(UNAVAILABLE.into()));
        }
        let hash = token_hash(&request.confirmacao);
        let mut work = self.work.lock().map_err(|_| Error::Internal)?;
        let mut conn = self.connection()?;
        crate::delegation::recover(&self.ctx, &conn).map_err(Error::Invalid)?;
        if let Some(id) = db(conn
            .query_row(
                "SELECT id FROM execucoes WHERE confirmacao_hash=?1",
                [&hash],
                |row| row.get::<_, String>(0),
            )
            .optional())?
        {
            return read(&conn, &id);
        }
        if work.closing {
            return Err(Error::Conflict("O painel está encerrando."));
        }
        if request.tarefa.len() > MAX_TASK_BYTES
            || request.tarefa.trim().is_empty()
            || request.tarefa.contains('\0')
        {
            return Err(Error::Invalid(
                "Informe uma tarefa textual de até 64 KiB, sem caracteres NUL.".into(),
            ));
        }
        let confirmation = work
            .confirmations
            .get(&hash)
            .filter(|entry| entry.created.elapsed() < CONFIRMATION_LIFETIME)
            .ok_or_else(|| Error::Invalid(UNAVAILABLE.into()))?;
        let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
        let profile = panel_files::load_with_store(&self.ctx, &tx).map_err(Error::Invalid)?;
        let (candidate, _) = chosen(
            &profile,
            &confirmation.role,
            &confirmation.candidate.id,
            catalog,
        )?;
        if *candidate != confirmation.candidate {
            return Err(Error::Invalid(
                "O candidato mudou desde a prévia. Confirme novamente.".into(),
            ));
        }
        supports(candidate)?;
        let limits =
            validation::limits(&json!({"limites": profile.limites})).map_err(Error::Invalid)?;
        crate::routing::check_budget(&tx, &limits).map_err(Error::Invalid)?;
        let concurrent_limit = limits["delegados_simultaneos"]
            .as_u64()
            .unwrap_or(1)
            .min(MAX_RUNNING);
        let active: u64 = db(tx.query_row(
            &format!("SELECT COUNT(*) FROM execucoes WHERE {ACTIVE}"),
            [],
            |row| row.get(0),
        ))?;
        if active >= concurrent_limit {
            return Err(Error::Conflict("Limite de execuções simultâneas atingido."));
        }
        let seconds = match limits["reserva_prazo_segundos"].as_u64() {
            Some(seconds) if seconds > 0 => seconds.min(MAX_SECONDS),
            _ => MAX_SECONDS,
        };
        let id = panel_files::random_id().map_err(|_| Error::Internal)?;
        let candidate_json = serde_json::to_string(candidate).map_err(|_| Error::Internal)?;
        db(tx.execute(
            "INSERT INTO execucoes(id,confirmacao_hash,papel,candidato,estado,criada_em)
             VALUES (?1,?2,?3,?4,'pendente',?5)",
            params![id, hash, confirmation.role, candidate_json, state::now()],
        ))?;
        let payload = read(&tx, &id)?;
        db(tx.commit())?;
        work.confirmations.remove(&hash);
        let cancelled = Arc::new(AtomicBool::new(false));
        work.running.insert(id.clone(), cancelled.clone());
        let manager = Arc::clone(self);
        let candidate = candidate.clone();
        tokio::task::spawn_blocking(move || {
            if Self::run(
                &manager.ctx,
                &id,
                &candidate,
                &request.tarefa,
                &[],
                Duration::from_secs(seconds),
                &cancelled,
            )
            .is_err()
            {
                eprintln!("Falha ao atualizar o histórico de execução do painel.");
            }
            if let Ok(mut work) = manager.work.lock() {
                work.running.remove(&id);
            }
        });
        Ok(payload)
    }

    pub(crate) fn list(&self, page: Page) -> Result<Value> {
        let conn = self.connection()?;
        crate::delegation::recover(&self.ctx, &conn).map_err(Error::Invalid)?;
        let before = if let Some(id) = page.antes {
            if !valid_id(&id) {
                return Err(Error::NotFound);
            }
            Some(
                db(conn
                    .query_row("SELECT rowid FROM execucoes WHERE id=?1", [id], |row| {
                        row.get::<_, i64>(0)
                    })
                    .optional())?
                .ok_or(Error::NotFound)?,
            )
        } else {
            None
        };
        let mut stmt = db(conn.prepare(&format!(
            "SELECT {COLUMNS} FROM execucoes WHERE rowid <= ?1 ORDER BY rowid DESC LIMIT ?2"
        )))?;
        let mut items = db(db(stmt.query_map(
            params![
                before.map_or(i64::MAX, |rowid| rowid.saturating_sub(1)),
                PAGE_SIZE + 1
            ],
            Execution::from_row,
        ))?
        .collect::<rusqlite::Result<Vec<_>>>())?;
        let has_more = items.len() > PAGE_SIZE;
        items.truncate(PAGE_SIZE);
        let previous = items.last().filter(|_| has_more).map(|item| &item.id);
        Ok(json!({"execucoes": items, "anterior": previous}))
    }

    pub(crate) fn get(&self, id: &str) -> Result<Value> {
        read(&self.connection()?, id)
    }

    pub(crate) fn cancel(&self, id: &str) -> Result<Value> {
        let work = self.work.lock().map_err(|_| Error::Internal)?;
        let conn = self.connection()?;
        db(conn.execute(
            "UPDATE execucoes
             SET estado=CASE estado WHEN 'pendente' THEN 'cancelada' ELSE 'cancelando' END,
                 finalizada_em=CASE estado WHEN 'pendente' THEN ?2 ELSE NULL END
             WHERE id=?1 AND estado IN ('pendente','executando')",
            params![id, state::now()],
        ))?;
        if let Some(flag) = work.running.get(id) {
            flag.store(true, Ordering::Release);
        }
        read(&conn, id)
    }

    pub(crate) fn shutdown(&self) {
        if let Ok(mut work) = self.work.lock() {
            work.closing = true;
            for flag in work.running.values() {
                flag.store(true, Ordering::Release);
            }
        }
    }

    pub(crate) fn run(
        ctx: &Context,
        id: &str,
        candidate: &Candidate,
        task: &str,
        captures: &[crate::visual::Capture],
        timeout: Duration,
        cancelled: &AtomicBool,
    ) -> Result<()> {
        let conn = panel_files::store(ctx).map_err(|_| Error::Internal)?;
        let updated = db(conn.execute(
            "UPDATE execucoes SET estado='executando', iniciada_em=?2 WHERE id=?1 AND estado='pendente'",
            params![id, state::now()],
        ))?;
        drop(conn);
        if updated == 0 {
            return Ok(());
        }
        let start = Instant::now();
        let output = runner::run(
            &candidate.cli,
            &candidate.modelo,
            &candidate.esforco,
            runner::Input {
                prompt: task,
                captures,
            },
            &ctx.pasta,
            timeout,
            cancelled,
        );
        let elapsed = start.elapsed().as_millis() as u64;
        let (status, response, error, code, input, cached, output, cost) = match output {
            Ok(result) => (
                "concluida",
                Some(result.response),
                None,
                None,
                result.input_tokens,
                result.cached_input_tokens,
                result.output_tokens,
                result.cost_usd,
            ),
            Err(error) if error.code() == "cancelled" => {
                ("cancelada", None, None, None, None, None, None, None)
            }
            Err(error) => (
                "falhou",
                None,
                Some(error.message()),
                Some(error.code()),
                None,
                None,
                None,
                None,
            ),
        };
        db(panel_files::store(ctx)
            .map_err(|_| Error::Internal)?
            .execute(
                "UPDATE execucoes SET
                 estado=CASE estado WHEN 'cancelando' THEN 'cancelada' ELSE ?2 END,
                 finalizada_em=?3, duracao_ms=?4,
                 resultado=CASE estado WHEN 'cancelando' THEN NULL ELSE ?5 END,
                 erro=CASE estado WHEN 'cancelando' THEN NULL ELSE ?6 END,
                 erro_codigo=CASE estado WHEN 'cancelando' THEN NULL ELSE ?7 END,
                 tokens_entrada=?8, tokens_entrada_cache=?9, tokens_saida=?10, custo_usd=?11
             WHERE id=?1 AND estado IN ('executando','cancelando')",
                params![
                    id,
                    status,
                    state::now(),
                    elapsed,
                    response,
                    error,
                    code,
                    input.and_then(|n| i64::try_from(n).ok()),
                    cached.and_then(|n| i64::try_from(n).ok()),
                    output.and_then(|n| i64::try_from(n).ok()),
                    cost.filter(|n| n.is_finite() && *n >= 0.0)
                ],
            ))?;
        Ok(())
    }
}

pub(crate) fn read(conn: &Connection, id: &str) -> Result<Value> {
    if !valid_id(id) {
        return Err(Error::NotFound);
    }
    let (execution, result) = db(conn
        .query_row(
            &format!("SELECT {COLUMNS},resultado FROM execucoes WHERE id=?1"),
            [id],
            |row| Ok((Execution::from_row(row)?, row.get::<_, Option<String>>(14)?)),
        )
        .optional())?
    .ok_or(Error::NotFound)?;
    let mut entry = serde_json::to_value(execution).map_err(|_| Error::Internal)?;
    entry["resultado"] = json!(result);
    Ok(json!({"execucao": entry}))
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}

pub(crate) fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

fn chosen<'a>(
    profile: &'a Profile,
    papel: &str,
    id: &str,
    catalog: &Value,
) -> Result<(&'a Candidate, Vec<String>)> {
    let role = profile
        .papeis
        .get(papel)
        .filter(|role| role.ativo)
        .ok_or_else(|| Error::Invalid("Papel inativo ou não configurado.".into()))?;
    if role.fixado.as_deref().is_some_and(|pin| pin != id) {
        return Err(Error::Invalid(
            "A escolha difere do candidato fixado.".into(),
        ));
    }
    let candidate = role
        .candidatos
        .iter()
        .find(|candidate| candidate.id == id)
        .ok_or_else(|| Error::Invalid("Candidato não encontrado no perfil salvo.".into()))?;
    let check = candidate.check(catalog);
    if let Some(error) = check.error {
        return Err(Error::Invalid(error));
    }
    Ok((candidate, check.warnings))
}

fn supports(candidate: &Candidate) -> Result<()> {
    if candidate.esforco.is_empty() && matches!(candidate.cli.as_str(), "codex" | "claude") {
        return Err(Error::Invalid(
            "Configure um esforço explícito no candidato antes de executar.".into(),
        ));
    }
    runner::supports(&candidate.cli, &candidate.modelo, &candidate.esforco)
        .map_err(|error| Error::Invalid(error.message().into()))
}
