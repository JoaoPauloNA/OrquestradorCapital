use crate::{
    Context, IO_ERROR, ToolResult, attach_contract, manifest, read_regular, state, validation,
};
use regex::Regex;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const ROLES: [&str; 5] = ["CP", "LE", "SA", "QA1", "QA2"];
static ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(BRIEF|RELATORIO)-(CP|LE|SA|QA1|QA2)-(.+)\.(md|json)$").unwrap()
});
static CONFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^CONFERENCIA-CP-(.+)\.md$").unwrap());
static FINAL_STATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)estado final\s*:\s*(ENTREGAR|CORRIGIR|PENDENTE)\b").unwrap());
static VERDICT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?im)^[ \t]*veredito do cp[ \t]*:[ \t]*(aprovado|reprovado|pendente|bloqueado)\b")
        .unwrap()
});

struct Document {
    name: String,
    id: String,
    time: i64,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Brief,
    Report,
    Conference,
}

struct Item {
    document: Document,
    role: String,
}

fn millis(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_millis() as i64,
        Err(error) => -(error.duration().as_millis() as i64),
    }
}

fn scan(ctx: &Context) -> Result<(Vec<Item>, Vec<Document>), String> {
    let mut items = Vec::new();
    let mut conferences = Vec::new();
    for entry in fs::read_dir(&ctx.pasta).map_err(|_| IO_ERROR)? {
        let entry = entry.map_err(|_| IO_ERROR)?;
        let name = entry.file_name().into_string().unwrap_or_default();
        let item = ITEM.captures(&name);
        let conference = CONFERENCE.captures(&name);
        if item.is_none() && conference.is_none() {
            continue;
        }
        let file_type = entry.file_type().map_err(|_| IO_ERROR)?;
        if file_type.is_symlink() {
            return Err("Links simbólicos não são permitidos.".into());
        }
        if !file_type.is_file() {
            continue;
        }
        let time = millis(
            entry
                .metadata()
                .and_then(|m| m.modified())
                .map_err(|_| IO_ERROR)?,
        );
        if let Some(item) = item {
            let kind = if &item[1] == "BRIEF" {
                Kind::Brief
            } else {
                Kind::Report
            };
            let role = item[2].to_owned();
            let id = item[3].to_owned();
            items.push(Item {
                document: Document {
                    name,
                    id,
                    time,
                    kind,
                },
                role,
            });
        } else if let Some(conference) = conference {
            let id = conference[1].to_owned();
            conferences.push(Document {
                name,
                id,
                time,
                kind: Kind::Conference,
            });
        }
    }
    fn order(a: &Document, b: &Document) -> std::cmp::Ordering {
        a.time.cmp(&b.time).then_with(|| a.name.cmp(&b.name))
    }
    items.sort_by(|a, b| order(&a.document, &b.document));
    conferences.sort_by(order);
    Ok((items, conferences))
}

pub(crate) fn status(ctx: &Context) -> ToolResult {
    let profile = validation::profile(ctx)?;
    let limits = validation::limits(&profile)?;
    let qa2 = profile["QA2"]["ativo"] == true;
    let mut result = state::read(ctx, |state| {
        let reservations = state["reservas"]
            .as_object()
            .unwrap()
            .values()
            .filter(|reservation| reservation["ativa"] == true)
            .cloned()
            .collect::<Vec<_>>();
        let cycles = cycles(ctx, state, qa2, &reservations)?;
        let active = reservations
            .into_iter()
            .map(|mut reservation| {
                reservation["orfa"] = json!(state::orphaned(&reservation));
                reservation
            })
            .collect::<Vec<_>>();
        Ok(json!({
            "ciclos": cycles, "reservas_ativas": active, "contadores": state["ciclos"],
            "limites": limits, "qa2_ativo": qa2, "contrato_modelos": crate::CONTRACT
        }))
    })?;
    attach_contract(ctx, &mut result);
    Ok(result)
}

fn cycles(ctx: &Context, state: &Value, qa2: bool, active: &[Value]) -> Result<Vec<Value>, String> {
    let (items, conferences) = scan(ctx)?;
    let cps = items
        .iter()
        .filter(|item| item.role == "CP" && item.document.kind == Kind::Brief)
        .map(|item| &item.document)
        .collect::<Vec<_>>();
    let mut numbered = HashMap::new();
    let mut cycle_order = Vec::new();
    for cp in &cps {
        let Some(n) = state::number(&cp.id) else {
            continue;
        };
        if items.iter().any(|i| {
            i.document.kind == Kind::Brief
                && matches!(i.role.as_str(), "SA" | "QA1")
                && state::number(&i.document.id) == Some(n)
        }) && numbered.insert(n, *cp).is_none()
        {
            cycle_order.push(n);
        }
    }

    let mut result = Vec::new();
    for n in cycle_order {
        let cp = numbered[n];
        let related = items
            .iter()
            .filter(|i| i.role != "CP" && state::number(&i.document.id) == Some(n))
            .collect::<Vec<_>>();
        let conference = conferences
            .iter()
            .rfind(|doc| state::number(&doc.id) == Some(n));
        result.push(cycle(ctx, cp, &related, conference, state, qa2, active)?);
    }

    if let Some(cp) = cps.iter().rev().find(|cp| {
        state::number(&cp.id)
            .and_then(|n| numbered.get(n))
            .is_none_or(|numbered_cp| !std::ptr::eq(*numbered_cp, **cp))
    }) {
        let n = state::number(&cp.id);
        if n.is_none_or(|n| !numbered.contains_key(n)) {
            let related = items
                .iter()
                .filter(|item| {
                    item.document.time >= cp.time
                        && item.role != "CP"
                        && state::number(&item.document.id)
                            .is_none_or(|n| !numbered.contains_key(n))
                })
                .collect::<Vec<_>>();
            let conference = conferences
                .iter()
                .rfind(|doc| doc.time >= cp.time && state::number(&doc.id) == n);
            result.push(cycle(ctx, cp, &related, conference, state, qa2, active)?);
        }
    }
    result.sort_by_key(|cycle| std::cmp::Reverse(stamp(cycle, "inicio")));
    Ok(result)
}

fn cycle(
    ctx: &Context,
    cp: &Document,
    items: &[&Item],
    conference: Option<&Document>,
    state: &Value,
    qa2: bool,
    active: &[Value],
) -> ToolResult {
    let mut cp_stage = json!({
        "papel": "CP", "status": if conference.is_some() { "concluido" } else { "rodando" },
        "id": cp.id, "rodadas": 1, "inicio": cp.time
    });
    if let Some(doc) = conference {
        cp_stage["fim"] = json!(doc.time);
        cp_stage["relatorio"] = json!(doc.name);
    }
    let mut stages = vec![cp_stage];
    for role in ROLES.into_iter().skip(1) {
        let mut briefs = items
            .iter()
            .filter(|i| i.role == role && i.document.kind == Kind::Brief)
            .map(|i| &i.document)
            .collect::<Vec<_>>();
        if role == "LE" {
            briefs.insert(0, cp);
        }
        let Some(brief) = briefs.last() else {
            let status = if conference.is_some() {
                "dispensado"
            } else {
                "aguardando"
            };
            stages.push(json!({"papel": role, "status": status, "rodadas": 0}));
            continue;
        };
        let report = items
            .iter()
            .rev()
            .find(|i| {
                i.role == role && i.document.kind == Kind::Report && i.document.time >= brief.time
            })
            .map(|i| &i.document);
        let mut stage = json!({
            "papel": role, "status": if report.is_some() { "concluido" } else { "rodando" },
            "rodadas": briefs.len(), "inicio": brief.time
        });
        if role != "LE" {
            stage["id"] = json!(brief.id);
        }
        if let Some(report) = report {
            if role == "LE" {
                stage["id"] = json!(report.id);
            }
            stage["fim"] = json!(report.time);
            stage["relatorio"] = json!(report.name);
            stage["validacao_relatorio"] = validation::report(ctx, &report.name)?;
        }
        stages.push(stage);
    }

    let cycle = state::number(&cp.id).unwrap_or(&cp.id);
    let reservations = active
        .iter()
        .filter(|r| r["ciclo"] == cycle)
        .collect::<Vec<_>>();
    let counts = state["ciclos"]
        .get(cycle)
        .cloned()
        .unwrap_or_else(state::empty_counter);
    let latest_doc = items
        .iter()
        .map(|i| i.document.time)
        .max()
        .unwrap_or(cp.time);
    let latest = latest_doc.max(conference.map_or(cp.time, |doc| doc.time));
    let next = next_step(&stages, &reservations, qa2, conference.is_some());
    let status = cycle_status(ctx, &stages, conference, &state["entregas"][cycle], qa2)?;
    let mut result = json!({
        "id": cp.id, "ciclo": cycle, "inicio": cp.time, "ultimo": latest,
        "etapas": stages, "reservas_ativas": reservations, "contadores": counts,
        "proximo_passo": next, "estado": status
    });
    if status == "ENCERRADO" {
        result["avisos"] = json!([
            "Conferência do CP sem Estado final ou Veredito do CP reconhecido; ciclo encerrado sem aprovação inferida."
        ]);
    }
    Ok(result)
}

fn cycle_status(
    ctx: &Context,
    stages: &[Value],
    conference: Option<&Document>,
    delivery: &Value,
    qa2: bool,
) -> Result<&'static str, String> {
    if let Some(doc) = conference {
        let content = read_regular(&ctx.pasta.join(&doc.name))?
            .replace("**", "")
            .replace("__", "");
        let normalized: String = content.nfd().filter(|c| !is_combining_mark(*c)).collect();
        if let Some(state) = FINAL_STATE.captures(&normalized) {
            return Ok(match state[1].to_ascii_uppercase().as_str() {
                "ENTREGAR" => "ENTREGAR",
                "CORRIGIR" => "CORRIGIR",
                _ => "PENDENTE",
            });
        }
        return Ok(match VERDICT.captures(&normalized) {
            Some(verdict) if verdict[1].eq_ignore_ascii_case("aprovado") => "ENTREGAR",
            Some(verdict) if verdict[1].eq_ignore_ascii_case("reprovado") => "CORRIGIR",
            Some(_) => "PENDENTE",
            None => "ENCERRADO",
        });
    }

    let (le, sa, qa1) = (&stages[1], &stages[2], &stages[3]);
    if !is_current(qa1, stamp(le, "inicio").max(activity(sa))) {
        return Ok("PENDENTE");
    }
    if delivery.is_object()
        && !manifest::verify(ctx, delivery).is_ok_and(|report| report["intacta"] == true)
    {
        return Ok("PENDENTE");
    }
    let first = qa_status(ctx, qa1)?;
    if first != "ENTREGAR" || !qa2 {
        return Ok(first);
    }
    let second = &stages[4];
    let consolidation = stamp(le, "fim").max(stamp(qa1, "fim")).max(activity(sa));
    if !is_current(second, consolidation) {
        return Ok("PENDENTE");
    }
    qa_status(ctx, second)
}

fn qa_status(ctx: &Context, stage: &Value) -> Result<&'static str, String> {
    let filename = stage["relatorio"].as_str().ok_or(IO_ERROR)?;
    let content = read_regular(&ctx.pasta.join(filename))?;
    let Ok(report) = serde_json::from_str::<Value>(&content) else {
        return Ok("CORRIGIR");
    };
    let verdict = report["verdict"].as_str().unwrap_or_default();
    if verdict.eq_ignore_ascii_case("blocked") || report["copia_intacta"] == false {
        return Ok("PENDENTE");
    }
    if !verdict.eq_ignore_ascii_case("pass") || stage["validacao_relatorio"]["valido"] != true {
        return Ok("CORRIGIR");
    }
    let critical = report["achados"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|finding| finding["severidade"].as_str())
        .any(|severity| {
            matches!(
                severity.trim().to_ascii_uppercase().as_str(),
                "P0" | "P1" | "P2"
            )
        });
    Ok(if critical { "CORRIGIR" } else { "ENTREGAR" })
}

fn stamp(value: &Value, key: &str) -> i64 {
    value[key].as_i64().unwrap_or_default()
}

fn activity(stage: &Value) -> i64 {
    stamp(stage, "inicio").max(stamp(stage, "fim"))
}

fn is_current(stage: &Value, after: i64) -> bool {
    stage.get("validacao_relatorio").is_some() && stamp(stage, "fim") >= after
}

fn sent_back(stage: &Value) -> bool {
    stage["validacao_relatorio"]["volta_ao_sa"] == true
}

fn next_step(stages: &[Value], active: &[&Value], qa2: bool, closed: bool) -> String {
    if closed {
        return "ciclo encerrado pela conferência do CP".into();
    }
    if let Some(reservation) = active.first() {
        let role = reservation["papel"].as_str().unwrap_or_default();
        return format!("aguardando {role} (reserva ativa)");
    }
    let (le, sa, first, second) = (&stages[1], &stages[2], &stages[3], &stages[4]);
    let le_start = stamp(le, "inicio");
    let author = activity(sa).max(le_start);
    let correction = stamp(le, "rodadas") > 1 && le["status"] == "rodando";
    if correction && activity(sa).max(activity(first)) < le_start {
        return "LE em correção: SA corrige".into();
    }
    if sa["status"] == "rodando" && activity(sa) >= le_start && activity(sa) > activity(first) {
        return "aguardando SA".into();
    }
    if is_current(first, author) {
        if sent_back(first) {
            return "QA1 devolveu: SA corrige".into();
        }
        let delivery = author.max(stamp(first, "fim"));
        if le["status"] != "concluido" || stamp(le, "fim") < delivery {
            return "aguardando LE consolidar a entrega".into();
        }
        let consolidation = delivery.max(stamp(le, "fim"));
        if is_current(second, consolidation) {
            return if sent_back(second) {
                "QA2 devolveu: SA corrige".into()
            } else {
                "pronto para a conferência do CP".into()
            };
        }
        if second["status"] == "rodando" && stamp(second, "inicio") >= consolidation {
            return "aguardando QA2".into();
        }
        return if qa2 {
            "pronto para QA2"
        } else {
            "pronto para a conferência do CP"
        }
        .into();
    }
    if first["status"] == "rodando" && stamp(first, "inicio") >= author {
        return "aguardando QA1".into();
    }
    if activity(sa) >= le_start {
        if sa["status"] == "rodando" {
            return "aguardando SA".into();
        }
        if sa["status"] == "concluido" {
            return "aguardando QA1".into();
        }
    }
    if correction {
        return "LE em correção: SA corrige".into();
    }
    if le["status"] == "concluido" {
        return "aguardando QA1".into();
    }
    "aguardando LE delegar ao SA".into()
}
