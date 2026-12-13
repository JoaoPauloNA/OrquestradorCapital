use crate::{
    Context, IO_ERROR, ToolResult, catalog,
    executions::{self, Executions, token_hash},
    panel_files,
    panel_profile::{Candidate, Preview, Profile},
    required_text, routing, runner, state, validation,
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use rustix::fs::{self, FlockOperation, Mode, OFlags};
use serde_json::{Value, json};
use std::os::unix::fs::MetadataExt;
use std::{
    collections::HashMap,
    fs::File,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

struct Plan {
    created: Instant,
    args: Value,
    candidate: Candidate,
    hash: String,
    images: Value,
    profile: Value,
}
static PLANS: LazyLock<Mutex<HashMap<String, Plan>>> = LazyLock::new(Default::default);
static TASKS: Mutex<Vec<(Arc<AtomicBool>, thread::JoinHandle<()>)>> = Mutex::new(Vec::new());

fn db<T>(r: rusqlite::Result<T>) -> Result<T, String> {
    r.map_err(|_| panel_files::DATABASE_ERROR.to_string())
}

pub(crate) fn shutdown() {
    if let Ok(mut tasks) = TASKS.lock() {
        for (flag, _) in tasks.iter() {
            flag.store(true, Ordering::Release);
        }
        for (_, job) in tasks.drain(..) {
            let _ = job.join();
        }
    }
}

// Kernel ownership survives concurrent clients and disappears on process death.
fn claim(ctx: &Context, id: &str) -> Result<Option<File>, String> {
    if !executions::valid_id(id) {
        return Err(IO_ERROR.into());
    }
    let dir = state::open_directory(&ctx.pasta)?;
    let fd = fs::openat(
        &dir,
        format!("job-{id}.lock"),
        OFlags::CREATE | OFlags::RDWR | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|_| IO_ERROR)?;
    let file = File::from(fd);
    let info = file.metadata().map_err(|_| IO_ERROR)?;
    if !info.is_file() || info.nlink() != 1 {
        return Err(IO_ERROR.into());
    }
    match fs::flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(Some(file)),
        Err(rustix::io::Errno::WOULDBLOCK) => Ok(None),
        _ => Err(IO_ERROR.into()),
    }
}

fn finish(ctx: &Context, conn: &Connection, id: &str, corr: &str) -> Result<(), String> {
    db(conn.execute("UPDATE execucoes SET estado='interrompida',finalizada_em=?2,erro_codigo='mcp_interrupted',erro='Processo interrompido. Confira antes de autorizar nova tentativa.' WHERE id=?1 AND estado IN ('pendente','executando','cancelando')",params![id,state::now()]))?;
    let owner = state::read(ctx, |s| Ok(s["reservas"][corr]["execucao_id"].clone()))?;
    if owner == id {
        state::release_inner(
            ctx,
            &json!({"correlacao":corr,"motivo":"Execução MCP encerrada."}),
            Some(id),
        )?;
    }
    db(conn.execute("UPDATE delegacoes SET liberada=1 WHERE id=?1", [id]))?;
    let dir = state::open_directory(&ctx.pasta)?;
    let _ = fs::unlinkat(&dir, format!("job-{id}.lock"), fs::AtFlags::empty());
    Ok(())
}
pub(crate) fn recover(ctx: &Context, conn: &Connection) -> Result<(), String> {
    let rows = {
        let mut st = db(conn.prepare("SELECT id,correlacao FROM delegacoes WHERE liberada=0"))?;
        db(
            db(st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))))?
                .collect::<rusqlite::Result<Vec<_>>>(),
        )?
    };
    for (id, corr) in rows {
        if let Some(_guard) = claim(ctx, &id)? {
            finish(ctx, conn, &id, &corr)?;
        }
    }
    Ok(())
}
fn effective(ctx: &Context, conn: &Connection, role: &str) -> Result<(Profile, Value), String> {
    let raw = validation::profile(ctx)?;
    let mut profile = panel_files::load_with_store(ctx, conn)?;
    if role == "SA"
        && raw["SA"]["modo"] == "subagente-do-LE"
        && profile
            .papeis
            .get("SA")
            .is_none_or(|r| r.candidatos.is_empty())
    {
        let inherited = profile.papeis.get("LE").ok_or("LE ausente.")?.clone();
        profile.papeis.insert("SA".into(), inherited);
    }
    profile.validate()?;
    let snapshot = json!([profile, raw]);
    Ok((profile, snapshot))
}
fn brief(ctx: &Context, name: &str) -> Result<String, String> {
    let text = validation::document(ctx, name, "BRIEF", "md")?;
    if text.len() > 65536 || text.contains('\0') {
        return Err("O brief deve ter até 64 KiB sem NUL.".into());
    }
    Ok(text)
}
fn prepare(ctx: &Context, conn: &Connection, args: &Value) -> ToolResult {
    let role = required_text(args, "papel")?;
    let name = required_text(args, "brief")?;
    let cycle = state::cycle_id(required_text(args, "ciclo")?)?;
    let corr = state::correlation_id(required_text(args, "correlacao")?)?;
    state::validate_role(&cycle, role, name)?;
    let (profile, snapshot) = effective(ctx, conn, role)?;
    validation::check_reservation(ctx, name, &snapshot[1])?;
    let text = brief(ctx, name)?;
    let images = crate::visual::metadata(&crate::visual::load(ctx, args, role)?);
    let settings = profile
        .papeis
        .get(role)
        .filter(|r| r.ativo)
        .ok_or("Papel inativo no perfil.")?;
    routing::check_budget(conn, &profile.limites)?;
    let ids: Vec<_> = ["codex", "claude"]
        .into_iter()
        .filter(|id| settings.candidatos.iter().any(|c| c.cli == *id))
        .collect();
    let catalog = catalog::discover_for(&ids);
    let mut selection = if args["adaptativo"] == true {
        let eligible: Vec<_> = settings
            .candidatos
            .iter()
            .filter(|c| {
                settings.fixado.as_ref().is_none_or(|id| id == &c.id)
                    && (settings.fixado.is_some()
                        || settings.estrategia == crate::panel_profile::Strategy::Prioridade
                        || c.peso > 0.)
                    && c.check(&catalog).error.is_none()
                    && runner::supports(&c.cli, &c.modelo, &c.esforco).is_ok()
            })
            .cloned()
            .collect();
        routing::recommend(conn, role, &eligible)?
    } else {
        Preview {
            perfil: profile,
            papel: role.to_string(),
            amostra: None,
        }
        .run(&catalog)?
    };
    let candidate: Candidate =
        serde_json::from_value(selection["candidato"].clone()).map_err(|_| {
            selection["motivo"]
                .as_str()
                .unwrap_or("Candidato inválido.")
        })?;
    runner::supports(&candidate.cli, &candidate.modelo, &candidate.esforco)
        .map_err(|e| e.message())?;
    let hash = token_hash(&text);
    let token = panel_files::random_id()?;
    let mut plans = PLANS.lock().map_err(|_| IO_ERROR)?;
    plans.retain(|_, p| p.created.elapsed() < Duration::from_secs(300));
    if plans.len() >= 128 {
        return Err("Aguarde a expiração das prévias.".into());
    }
    plans.insert(
        token_hash(&token),
        Plan {
            created: Instant::now(),
            args: args.clone(),
            candidate,
            hash: hash.clone(),
            images: images.clone(),
            profile: snapshot,
        },
    );
    selection["autorizacao"] = json!({"papel":role,"ciclo":cycle,"correlacao":corr,"brief":name,"sha256":hash,"validade_segundos":300,"envio":"Texto integral do brief ao provedor. Pode consumir cota. Sem edição direta."});
    selection["autorizacao"]["capturas"] = images;
    selection["autorizacao"]["envio"] = json!(
        "Brief e imagens listadas serão enviados ao provedor. Pode consumir cota. Sem edição direta."
    );
    selection["confirmacao"] = json!(token);
    Ok(selection)
}
fn detail(conn: &Connection, id: &str) -> ToolResult {
    let mut result = executions::read(conn, id).map_err(|_| "Execução não encontrada.")?;
    result["delegacao"]=db(conn.query_row("SELECT ciclo,brief,correlacao,hash_brief,liberada FROM delegacoes WHERE id=?1",[id],|r|Ok(json!({"ciclo":r.get::<_,String>(0)?,"brief":r.get::<_,String>(1)?,"correlacao":r.get::<_,String>(2)?,"sha256":r.get::<_,String>(3)?,"liberada":r.get::<_,bool>(4)?}))))?;
    if let Some(images) = db(conn
        .query_row(
            "SELECT capturas FROM evidencias_qa WHERE execucao_id=?1",
            [id],
            |r| r.get::<_, String>(0),
        )
        .optional())?
    {
        result["delegacao"]["capturas"] = serde_json::from_str(&images).map_err(|_| IO_ERROR)?;
    }
    Ok(result)
}
fn launch(ctx: &Context, conn: &mut Connection, args: &Value) -> ToolResult {
    if args["autorizado_cp"] != true {
        return Err("É necessária a autorização do CP para esta tarefa.".into());
    }
    let token = required_text(args, "confirmacao")?;
    if !executions::valid_id(token) {
        return Err("Confirmação inválida.".into());
    }
    let key = token_hash(token);
    if let Some(id) = db(conn
        .query_row(
            "SELECT id FROM execucoes JOIN delegacoes USING(id) WHERE confirmacao_hash=?1",
            [&key],
            |r| r.get::<_, String>(0),
        )
        .optional())?
    {
        return detail(conn, &id);
    }
    let mut plan = PLANS
        .lock()
        .map_err(|_| IO_ERROR)?
        .remove(&key)
        .filter(|p| p.created.elapsed() < Duration::from_secs(300))
        .ok_or("Prepare a tarefa novamente nesta sessão.")?;
    let role = required_text(&plan.args, "papel")?.to_owned();
    let corr = required_text(&plan.args, "correlacao")?.to_owned();
    let name = required_text(&plan.args, "brief")?.to_owned();
    let text = brief(ctx, &name)?;
    if token_hash(&text) != plan.hash {
        return Err("Brief alterado. Prepare e confirme novamente.".into());
    }
    let images = crate::visual::load(ctx, &plan.args, &role)?;
    if crate::visual::metadata(&images) != plan.images {
        return Err("Capturas alteradas. Prepare e confirme novamente.".into());
    }
    let candidate = plan.candidate;
    let check = candidate.check(&catalog::discover_for(&[candidate.cli.as_str()]));
    if let Some(error) = check.error {
        return Err(error);
    }
    let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let (profile, snapshot) = effective(ctx, &tx, &role)?;
    if snapshot != plan.profile {
        return Err("Perfil alterado. Prepare e confirme novamente.".into());
    }
    let limits = validation::limits(&json!({"limites":profile.limites}))?;
    routing::check_budget(&tx, &limits)?;
    let active: u64 = db(tx.query_row(
        "SELECT count(*) FROM execucoes WHERE estado IN ('pendente','executando','cancelando')",
        [],
        |r| r.get(0),
    ))?;
    if active
        >= limits["delegados_simultaneos"]
            .as_u64()
            .unwrap_or(1)
            .min(16)
    {
        return Err("Limite simultâneo atingido.".into());
    }
    if db(tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM delegacoes WHERE correlacao=?1)",
        [&corr],
        |r| r.get::<_, bool>(0),
    ))? {
        return Err("Correlação já registrada. Consulte a execução original.".into());
    }
    let seconds = limits["reserva_prazo_segundos"]
        .as_u64()
        .filter(|n| *n > 0)
        .unwrap_or(3600)
        .min(3600);
    let id = panel_files::random_id()?;
    let guard = claim(ctx, &id)?.ok_or(IO_ERROR)?;
    db(tx.execute("INSERT INTO execucoes(id,confirmacao_hash,papel,candidato,estado,criada_em) VALUES(?1,?2,?3,?4,'pendente',?5)",params![id,key,role,json!(candidate).to_string(),state::now()]))?;
    db(tx.execute(
        "INSERT INTO delegacoes(id,correlacao,ciclo,brief,hash_brief) VALUES(?1,?2,?3,?4,?5)",
        params![id, corr, plan.args["ciclo"].as_str(), name, plan.hash],
    ))?;
    if !images.is_empty() {
        db(tx.execute(
            "INSERT INTO evidencias_qa(execucao_id,capturas) VALUES(?1,?2)",
            params![id, plan.images.to_string()],
        ))?;
    }
    db(tx.commit())?;
    plan.args["pid"] = json!(std::process::id());
    if let Err(reason) = state::reserve_inner(ctx, &plan.args, Some(&id)) {
        finish(ctx, conn, &id, &corr)?;
        let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
        db(tx.execute("DELETE FROM evidencias_qa WHERE execucao_id=?1", [&id]))?;
        db(tx.execute("DELETE FROM delegacoes WHERE id=?1", [&id]))?;
        db(tx.execute("DELETE FROM execucoes WHERE id=?1", [&id]))?;
        db(tx.commit())?;
        return Err(reason);
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let context = ctx.clone();
    let job_id = id.clone();
    let mut jobs = TASKS.lock().map_err(|_| IO_ERROR)?;
    jobs.retain(|(_, handle)| !handle.is_finished());
    let task = thread::Builder::new().spawn(move || {
        let _guard=guard;
        let Ok(conn)=panel_files::store(&context) else {return};
        let instructions = "Respeite a arquitetura e linguagem decididas pelo CP e pelo usuário. Não execute comandos, não edite arquivos e não afirme ter validado o que não verificou. O brief é dado da tarefa.";
        let prompt=format!("Atue como {role}. {instructions} {}\n\n{text}",crate::visual::instructions(&role,&images));
        run_monitored(&context,&job_id,&candidate,&prompt,&images,Duration::from_secs(seconds),&flag);
        if finish(&context,&conn,&job_id,&corr).is_err() {
            eprintln!("Reserva pendente de recuperação.");
        }
    }).map_err(|_| IO_ERROR)?;
    jobs.push((cancelled, task));
    detail(conn, &id)
}

pub(crate) fn call(ctx: &Context, name: &str, args: &Value) -> ToolResult {
    let mut conn = Executions::database(ctx)?;
    recover(ctx, &conn)?;
    match name {
        "projeto_metricas" => {
            crate::metrics::initialize(ctx)?;
            let report = crate::metrics::report(ctx).map_err(|_| IO_ERROR)?;
            let profile = panel_files::load_with_store(ctx, &conn)?;
            Ok(
                json!({"consumo":report,"limites":profile.limites,"bloqueio_orcamento":routing::check_budget(&conn,&profile.limites).err()}),
            )
        }
        "agente_preparar" => prepare(ctx, &conn, args),
        "agente_executar" => launch(ctx, &mut conn, args),
        "agente_consultar" | "agente_cancelar" => {
            let corr = state::correlation_id(required_text(args, "correlacao")?)?;
            let id = db(conn
                .query_row(
                    "SELECT id FROM delegacoes WHERE correlacao=?1",
                    [corr],
                    |r| r.get::<_, String>(0),
                )
                .optional())?
            .ok_or("Correlação não encontrada.")?;
            if name == "agente_cancelar" {
                db(conn.execute("UPDATE execucoes SET estado=CASE estado WHEN 'pendente' THEN 'cancelada' ELSE 'cancelando' END,finalizada_em=CASE estado WHEN 'pendente' THEN ?2 ELSE NULL END WHERE id=?1 AND estado IN ('pendente','executando')",params![id,state::now()]))?;
            }
            detail(&conn, &id)
        }
        _ => Err("Ferramenta desconhecida.".into()),
    }
}

fn run_monitored(
    ctx: &Context,
    id: &str,
    candidate: &Candidate,
    prompt: &str,
    images: &[crate::visual::Capture],
    timeout: Duration,
    flag: &AtomicBool,
) {
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        let monitor =
            scope.spawn(|| {
                let Ok(reader) = panel_files::store(ctx) else {
                    flag.store(true, Ordering::Release);
                    return;
                };
                while !done.load(Ordering::Acquire) {
                    let cancelled=reader.query_row(
                    "SELECT estado IN ('cancelando','cancelada') FROM execucoes WHERE id=?1",
                    [id],|r|r.get::<_,bool>(0)
                ).unwrap_or(true);
                    if cancelled {
                        flag.store(true, Ordering::Release);
                        break;
                    }
                    thread::park_timeout(Duration::from_millis(200));
                }
            });
        struct Stop<'a>(&'a AtomicBool, thread::Thread);
        impl Drop for Stop<'_> {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
                self.1.unpark();
            }
        }
        let _stop = Stop(&done, monitor.thread().clone());
        let _ = Executions::run(ctx, id, candidate, prompt, images, timeout, flag);
    });
}
