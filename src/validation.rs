use crate::{Context, ToolResult};
use regex::Regex;
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::env;
use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{LazyLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

const DEFAULT_PROFILE: &str = "/root/projetos/mcp/fluxo/papeis.toml";
const READ_ERROR: &str = "Operação não concluída: verifique caminhos, permissões e integridade dos arquivos. Conteúdo omitido.";
const INVALID_FILE: &str = "Esperado arquivo regular de até 2 MB.";
const INVALID_JSON: &str = "JSON inválido: esperado um objeto, sem expor o conteúdo.";
const SYMLINK_ERROR: &str = "Links simbólicos não são permitidos.";
const REVIEWERS: [&str; 4] = [
    "REVISOR-VISUAL",
    "REVISOR-PERFORMANCE",
    "REVISOR-SEGURANCA",
    "REVISOR-ACESSIBILIDADE",
];

static LINE_BREAK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\r\n|[\r\n\x0b\x0c\u{85}\u{2028}\u{2029}]").unwrap());

fn lines(source: &str) -> impl Iterator<Item = &str> {
    LINE_BREAK.split(source)
}

fn whitespace(c: char) -> bool {
    matches!(c, '\u{9}'..='\u{d}' | '\u{1c}'..='\u{20}' | '\u{1680}'
        | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200a}'
        | '\u{2028}' | '\u{2029}' | '\u{205f}' | '\u{3000}')
}

fn blank(s: &str) -> bool {
    s.chars().all(whitespace)
}

fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn contains(v: &Value, field: &str) -> bool {
    v.as_object().is_some_and(|map| map.contains_key(field))
}

pub fn call(ctx: &Context, name: &str, args: &Value) -> Option<ToolResult> {
    fn arquivo(args: &Value) -> Result<&str, String> {
        args["arquivo"]
            .as_str()
            .filter(|name| !blank(name))
            .ok_or_else(|| "arquivo deve ser texto não vazio.".into())
    }

    let result = match name {
        "perfil_ler" => profile(ctx).and_then(|profile| {
            Ok(json!({
                "limites": limits(&profile)?,
                "papeis": profile,
                "contrato_modelos": 1,
            }))
        }),
        "perfil_validar" => validate_profile(ctx, args["testar_acesso"].as_str()),
        "relatorio_validar" => arquivo(args).and_then(|file| report(ctx, file)),
        "brief_validar" => arquivo(args).and_then(|file| brief(ctx, file)),
        "revisores_exigidos" => arquivo(args).and_then(|file| reviewers(ctx, file)),
        _ => return None,
    };

    Some(result.and_then(|mut value| {
        if matches!(
            name,
            "perfil_validar" | "relatorio_validar" | "brief_validar"
        ) {
            crate::attach_contract(ctx, &mut value);
        }
        crate::tool_output(value)
    }))
}

fn file_exists(path: &Path, reject_symlink: bool) -> Result<Option<bool>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if reject_symlink && meta.is_symlink() => Err(SYMLINK_ERROR.into()),
        Ok(meta) => Ok(Some(meta.is_file())),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(_) => Err(READ_ERROR.into()),
    }
}

fn read_regular(path: &Path) -> Result<String, String> {
    if file_exists(path, false)? != Some(true) {
        return Err(INVALID_FILE.into());
    }

    crate::read_regular(path)
}

pub(crate) fn document(
    ctx: &Context,
    name: &str,
    prefix: &str,
    ext: &str,
) -> Result<String, String> {
    let stem = name
        .strip_prefix(prefix)
        .and_then(|name| name.strip_prefix('-'))
        .and_then(|name| name.strip_suffix(&format!(".{ext}")));
    if !stem.is_some_and(|stem| !stem.is_empty())
        || name.contains(['/', '\\', '\0'])
        || !matches!(
            Path::new(name).components().next(),
            Some(Component::Normal(_))
        )
    {
        return Err(format!(
            "Nome fora do padrão {prefix}-*.{ext} na pasta do fluxo."
        ));
    }

    let path = ctx.pasta.join(name);
    if file_exists(&path, true)? != Some(true) {
        return Err("Documento não encontrado na pasta do fluxo.".into());
    }
    read_regular(&path)
}

fn reference(ctx: &Context, name: &str, prefix: &str, ext: &str) -> Result<String, String> {
    let path = Path::new(name);
    if !path.is_absolute() {
        return document(ctx, name, prefix, ext);
    }

    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            other => normalized.push(other),
        }
    }
    if normalized.parent() != Some(ctx.pasta.as_path()) {
        return Err("Referência fora da pasta do fluxo.".into());
    }
    document(
        ctx,
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default(),
        prefix,
        ext,
    )
}

pub(crate) fn profile(ctx: &Context) -> ToolResult {
    let local_path = ctx.pasta.join("papeis.toml");
    let local = file_exists(&local_path, true)?
        .map(|_| read_regular(&local_path))
        .transpose()?;
    profile_with_local(ctx, local.as_deref())
}

pub(crate) fn profile_with_local(ctx: &Context, local: Option<&str>) -> ToolResult {
    let default_path = ctx
        .perfil_padrao
        .as_deref()
        .unwrap_or_else(|| Path::new(DEFAULT_PROFILE));
    let mut result = if ctx.perfil_padrao.is_none() && file_exists(default_path, false)?.is_none() {
        Map::new()
    } else {
        parse_profile(&read_regular(default_path)?)?
    };

    if let Some(local) = local {
        for (role, fields) in parse_profile(local)? {
            let merged = result
                .entry(role)
                .or_insert_with(|| Value::Object(Map::new()));
            if let (Some(merged), Value::Object(fields)) = (merged.as_object_mut(), fields) {
                merged.extend(fields);
            }
        }
    }
    let result = Value::Object(result);
    limits(&result)?;
    Ok(result)
}

pub(crate) fn limits(profile: &Value) -> ToolResult {
    let mut limits = json!({
        "delegados_simultaneos": 4,
        "rodadas_qa1": 5,
        "correcoes_le": 3,
        "analises_qa2": 3,
        "reserva_prazo_segundos": 3600,
    });

    if let Some(fields) = profile["limites"].as_object() {
        for (name, value) in fields {
            let budget = matches!(name.as_str(), "orcamento_centavos_usd" | "orcamento_tokens");
            if !budget && !contains(&limits, name) {
                return Err("Chave desconhecida em [limites]. Consulte README.".into());
            }
            let minimum = u64::from(!budget && name != "reserva_prazo_segundos");
            if !value.as_u64().is_some_and(|n| {
                (minimum..=if budget { 1_000_000_000 } else { 1_000_000 }).contains(&n)
            }) {
                return Err("Informe um limite inteiro no intervalo permitido. Prazo e orçamento aceitam zero.".into());
            }
            limits[name] = value.clone();
        }
    }
    Ok(limits)
}

static TOML_SECTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\[([A-Za-z_][A-Za-z0-9_-]*)\]$").unwrap());
static TOML_FIELD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Za-z_][A-Za-z0-9_-]*)(?-u:\s)*=(?-u:\s)*(.+)$").unwrap());
static TOML_INTEGER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[+-]?(0|[1-9][0-9]*)$").unwrap());

fn parse_profile(text: &str) -> Result<Map<String, Value>, String> {
    let mut sections = Map::new();
    let mut section = None;
    for (index, original) in lines(text).enumerate() {
        let invalid = || {
            format!(
                "TOML inválido ou fora do subconjunto suportado, linha {} (conteúdo omitido).",
                index + 1,
            )
        };
        let line = without_comment(original).trim_matches(whitespace);
        if line.is_empty() {
            continue;
        }
        if let Some(captures) = TOML_SECTION.captures(line) {
            let name = captures.get(1).unwrap().as_str();
            if sections.contains_key(name) {
                return Err(invalid());
            }
            sections.insert(name.into(), Value::Object(Map::new()));
            section = Some(name);
            continue;
        }

        let section = section.ok_or_else(invalid)?;
        let fields = sections[section].as_object_mut().unwrap();
        let captures = TOML_FIELD.captures(line).ok_or_else(invalid)?;
        let key = &captures[1];
        if fields.contains_key(key) {
            return Err(invalid());
        }

        let raw = captures[2].trim_matches(whitespace);
        let value = match raw {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            raw if TOML_INTEGER.is_match(raw) => {
                Value::from(raw.parse::<i64>().map_err(|_| invalid())?)
            }
            raw if raw.starts_with('"') && raw.ends_with('"') => {
                Value::String(serde_json::from_str(raw).map_err(|_| invalid())?)
            }
            raw => {
                let literal = raw
                    .strip_prefix('\'')
                    .and_then(|raw| raw.strip_suffix('\''))
                    .filter(|raw| !raw.contains('\''))
                    .ok_or_else(invalid)?;
                Value::String(literal.to_owned())
            }
        };
        fields.insert(key.into(), value);
    }
    Ok(sections)
}

fn without_comment(line: &str) -> &str {
    let mut quote = None;
    let mut escaped = false;
    for (index, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match (quote, c) {
            (Some('"'), '\\') => escaped = true,
            (Some(q), c) if q == c => quote = None,
            (None, '"' | '\'') => quote = Some(c),
            (None, '#') => return &line[..index],
            _ => {}
        }
    }
    line
}

fn provider(cli: &str) -> Option<&'static str> {
    match cli {
        "codex" => Some("openai"),
        "claude" => Some("anthropic"),
        "agy" => Some("google"),
        _ => None,
    }
}

fn executable(cli: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?).find_map(|directory| {
        if directory.as_os_str().is_empty() || blank(&directory.to_string_lossy()) {
            return None;
        }
        let path = directory.join(cli);
        let meta = path.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        #[cfg(unix)]
        {
            use std::ffi::CString;
            use std::os::unix::ffi::OsStrExt;
            let path_arg = CString::new(path.as_os_str().as_bytes()).ok()?;
            // The path is NUL-terminated and access only inspects permissions.
            if unsafe { libc::access(path_arg.as_ptr(), libc::X_OK) } != 0 {
                return None;
            }
        }
        std::path::absolute(path).ok()
    })
}

fn agy_models(path: &Path) -> Option<HashSet<String>> {
    const CATALOG_LIMIT: u64 = 1_000_000;
    let mut command = Command::new(path);
    command
        .arg("models")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().ok()?;
    let stdout = child.stdout.take().expect("stdout is piped");
    let (sender, receiver) = mpsc::channel();
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout
            .take(CATALOG_LIMIT + 1)
            .read_to_end(&mut bytes)
            .ok()
            .filter(|&size| size <= CATALOG_LIMIT as usize)
            .map(|_| bytes);
        let _ = sender.send(result);
    });

    if reader.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return None,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }

    let bytes = receiver.recv_timeout(Duration::from_secs(1)).ok()??;
    Some(
        lines(&String::from_utf8_lossy(&bytes))
            .filter_map(|line| line.split_once('\t'))
            .map(|(model, _)| model.trim_matches(whitespace).to_owned())
            .collect(),
    )
}

fn validate_profile(ctx: &Context, probe: Option<&str>) -> ToolResult {
    let profile = profile(ctx)?;
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let qa2 = profile["QA2"]["ativo"] == true;
    let mut models = None;

    let roles = ["CP", "SA"]
        .into_iter()
        .filter(|r| contains(&profile[r], "cli") || contains(&profile[r], "modelo"))
        .chain(["LE", "QA1"])
        .chain(qa2.then_some("QA2"))
        .chain(
            REVIEWERS
                .into_iter()
                .filter(|role| contains(&profile, role)),
        );
    let roles: Vec<_> = roles.collect();
    let probe = probe.map(|role| {
        if role == "SA" && profile["SA"]["modo"] == "subagente-do-LE" {
            "LE"
        } else {
            role
        }
    });
    if probe.is_some_and(|role| !roles.contains(&role)) {
        return Err("Informe um papel ativo do perfil para testar_acesso.".into());
    }
    let ids: Vec<_> = ["codex", "claude"]
        .into_iter()
        .filter(|cli| roles.iter().any(|role| profile[role]["cli"] == *cli))
        .collect();
    let catalog = crate::catalog::discover_for(&ids);
    let mut availability = Map::new();
    for role in roles {
        let config = &profile[role];
        if contains(config, "esforco") && blank(string(&config["esforco"])) {
            errors.push(format!(
                "{role}: esforco deve ser texto não vazio quando informado."
            ));
        }

        let cli = string(&config["cli"]);
        let model = string(&config["modelo"]);
        if provider(cli).is_none() {
            errors.push(format!(
                "{role}: CLI desconhecida; use codex, claude ou agy."
            ));
            continue;
        }

        if blank(model) {
            errors.push(format!("{role}: modelo não definido."));
            continue;
        }
        if cli == "agy" {
            let Some(path) = executable(cli) else {
                errors.push(format!("{role}: CLI {cli} não instalada no PATH."));
                continue;
            };
            let catalog = models.get_or_insert_with(|| agy_models(&path).unwrap_or_default());
            if catalog.is_empty() {
                warnings.push(format!("{role}: agy models não retornou catálogo; existência do modelo não conferida, como no fluxo.py."));
            } else if !catalog.contains(model) {
                errors.push(format!(
                    "{role}: modelo não conhecido pelo Agy (consulte agy models)."
                ));
            }
        } else {
            let check =
                crate::panel_profile::check_model(&catalog, cli, model, string(&config["esforco"]));
            availability.insert(
                role.to_string(),
                json!({"catalogo_confirmado":check.listed,"acesso":"nao_testado"}),
            );
            if let Some(error) = check.error {
                errors.push(format!("{role}: {error}"));
            }
            warnings.extend(check.warnings.into_iter().map(|w| format!("{role}: {w}")));
        }
    }

    for role in REVIEWERS {
        if contains(&profile, role)
            && profile[role]["cli"] == profile["LE"]["cli"]
            && profile[role]["modelo"] == profile["LE"]["modelo"]
        {
            warnings.push(format!("{role}: mesmo agente/modelo do LE; use sessão independente e preferencialmente outro provedor."));
        }
    }

    let mut author = string(&profile["SA"]["provedor"]);
    if blank(author) {
        author = string(&profile["LE"]["cli"]);
    }
    if let Some(author) = provider(author) {
        for role in ["QA1"].into_iter().chain(qa2.then_some("QA2")) {
            if provider(string(&profile[role]["cli"])) == Some(author) {
                warnings.push(format!(
                    "{role}: mesmo provedor do autor; outro provedor é preferido, não obrigatório."
                ));
            }
        }
    }

    for (role, field) in [("LE", "subagentes"), ("QA2", "ativo")] {
        let value = &profile[role][field];
        if !value.is_null() && !value.is_boolean() {
            errors.push(format!("{role}: {field} deve ser booleano."));
        }
    }
    if profile["SA"]["modo"] == "subagente-do-LE" && profile["LE"]["subagentes"] != true {
        errors.push("SA é subagente do LE, mas [LE] subagentes não é true.".into());
    }

    if let Some(role) = probe {
        if !availability.contains_key(role) {
            errors.push(format!(
                "{role}: teste de acesso exige um modelo Codex ou Claude configurado."
            ));
        } else if errors.is_empty() {
            let config = &profile[role];
            let effort = config["esforco"].as_str().unwrap_or("medium");
            let response = crate::runner::run(
                string(&config["cli"]),
                string(&config["modelo"]),
                effort,
                crate::runner::Input {
                    prompt: "Responda apenas OK.",
                    captures: &[],
                },
                &ctx.pasta,
                Duration::from_secs(40),
                &std::sync::atomic::AtomicBool::new(false),
            );
            match response {
                Ok(_) => availability[role]["acesso"] = json!("confirmado"),
                Err(error) => {
                    availability[role]["acesso"] = json!("falhou");
                    errors.push(format!("{role}: {} ({})", error.message(), error.code()));
                }
            }
        }
    }
    let mut result = json!({
        "valido": errors.is_empty(),
        "erros": errors,
        "avisos": warnings,
        "qa2_ativo": qa2,
        "limites": limits(&profile)?,
    });
    if !availability.is_empty() {
        result["modelos"] = Value::Object(availability);
    }
    Ok(result)
}

struct StrictJson(Value);

impl<'de> Deserialize<'de> for StrictJson {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct StrictVisitor;
        impl<'de> Visitor<'de> for StrictVisitor {
            type Value = Value;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("JSON sem chaves duplicadas")
            }

            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Value, E> {
                Ok(Value::Bool(value))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Value, E> {
                Ok(Value::from(value))
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Value, E> {
                Ok(Value::from(value))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Value, E> {
                Ok(Value::from(value))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Value, E> {
                Ok(Value::from(value))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
                let mut values = Vec::new();
                while let Some(StrictJson(value)) = seq.next_element()? {
                    values.push(value);
                }
                Ok(Value::Array(values))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
                let mut values = Map::new();
                while let Some(key) = map.next_key::<String>()? {
                    if values.contains_key(&key) {
                        return Err(de::Error::custom("chave duplicada"));
                    }
                    let StrictJson(value) = map.next_value()?;
                    values.insert(key, value);
                }
                Ok(Value::Object(values))
            }
        }

        deserializer.deserialize_any(StrictVisitor).map(Self)
    }
}

fn parse_report(source: &str) -> ToolResult {
    serde_json::from_str::<StrictJson>(source)
        .ok()
        .map(|parsed| parsed.0)
        .filter(Value::is_object)
        .ok_or_else(|| INVALID_JSON.into())
}

fn evidence(value: &Value) -> bool {
    match value {
        Value::String(s) => !blank(s),
        Value::Array(items) => !items.is_empty() && items.iter().all(evidence),
        Value::Object(map) => map.values().any(evidence),
        _ => false,
    }
}

fn severe(value: &Value) -> bool {
    matches!(string(value).to_uppercase().as_str(), "P0" | "P1" | "P2")
}

fn validate_criteria(criteria: &Value, modern: bool, errors: &mut Vec<String>) {
    let items: Vec<&Value> = match criteria {
        Value::Array(items) => items.iter().collect(),
        Value::Object(items) => items.values().collect(),
        _ => Vec::new(),
    };

    if items.is_empty() {
        errors.push("Critérios devem conter pelo menos um item com evidência.".into());
    }
    for (index, item) in items.into_iter().enumerate() {
        let position = index + 1;
        if !item.is_object() {
            errors.push(format!("Critério {position} deve ser objeto."));
            continue;
        }
        if !evidence(&item["evidencia"]) {
            errors.push(format!(
                "Critério {position} precisa de evidência não vazia."
            ));
        }
        if !modern {
            continue;
        }
        if blank(string(&item["id"])) || !item["atendido"].is_boolean() {
            errors.push("Critério precisa de id e atendido booleano.".into());
        }

        let evidences = list(&item["evidencias"]);
        if item["atendido"] == true && evidences.is_empty() {
            errors.push("Critério atendido exige evidencias não vazias.".into());
        }
        for entry in evidences {
            let known_type = matches!(
                string(&entry["tipo"]),
                "codigo" | "teste" | "comando" | "arquivo" | "medicao" | "captura"
            );
            if !known_type || !evidence(&entry["ref"]) || !evidence(&entry["resultado"]) {
                errors
                    .push("Item de evidencias precisa de tipo permitido, ref e resultado.".into());
            }
        }
    }
}

fn validate_findings(
    findings: &Value,
    pass: bool,
    modern: bool,
    qa: bool,
    errors: &mut Vec<String>,
) -> bool {
    if qa && !findings.is_array() {
        errors.push("Relatório QA deve declarar achados como lista (pode ser vazia).".into());
    }
    if !findings.is_null() && !findings.is_array() {
        errors.push("achados deve ser lista.".into());
    }

    let mut severe_found = false;
    for item in list(findings) {
        if !item.is_object() {
            errors.push("Achado deve ser objeto.".into());
            continue;
        }
        if severe(&item["severidade"]) {
            severe_found = true;
            if modern && pass {
                errors.push("pass não pode conter achados P0–P2.".into());
            }
        }
        if !qa {
            continue;
        }
        if !matches!(
            string(&item["severidade"]).to_uppercase().as_str(),
            "P0" | "P1" | "P2" | "P3"
        ) {
            errors.push("Severidade deve ser P0–P3.".into());
        }
        if blank(string(&item["arquivo"])) && blank(string(&item["onde"])) {
            errors.push("Achado exige arquivo ou onde.".into());
        }
        if contains(item, "linha")
            && !item["linha"]
                .as_f64()
                .is_some_and(|line| line >= 1.0 && line.fract() == 0.0 && line <= i64::MAX as f64)
        {
            errors.push("linha deve ser inteiro positivo.".into());
        }
        if matches!(
            string(&item["categoria"]),
            "estetica" | "estética" | "visual"
        ) {
            for key in ["captura", "onde", "impacto", "correcao", "reteste"] {
                if blank(string(&item[key])) {
                    errors.push(format!("Achado estético exige {key}."));
                }
            }
        }
        if !evidence(&item["evidencia"]) {
            errors.push("Achado exige evidência.".into());
        }
    }
    severe_found
}

fn validate_responses(responses: &Value, errors: &mut Vec<String>) {
    if !responses.is_array() {
        errors.push("SA de correção exige respostas_aos_achados.".into());
    }
    let mut ids = HashSet::new();
    for item in list(responses) {
        if !item.is_object() {
            errors.push("Resposta deve ser objeto.".into());
            continue;
        }
        let id = string(&item["id"]);
        let mut status = string(&item["status"]);
        if blank(status) {
            status = string(&item["resposta"]);
        }
        if blank(id) || !ids.insert(id) {
            errors.push("Resposta precisa de id único.".into());
        }
        if contains(item, "status")
            && contains(item, "resposta")
            && item["status"] != item["resposta"]
        {
            errors.push("status e resposta divergentes.".into());
        }
        match status {
            "corrigido" => {
                if !(evidence(&item["evidencia"])
                    || evidence(&item["teste_de_regressao"])
                        && evidence(&item["evidencia_falha_antes"])
                        && evidence(&item["evidencia_passa_depois"]))
                {
                    errors.push(
                        "Correção exige evidência ou teste de regressão com logs antes/depois."
                            .into(),
                    );
                }
            }
            "contestado" => {
                if !evidence(&item["motivo"]) || !evidence(&item["evidencia"]) {
                    errors.push("Contestação exige motivo e evidência.".into());
                }
            }
            _ => errors.push("status deve ser corrigido ou contestado.".into()),
        }
    }
}

static QA_REPORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^RELATORIO-(QA[12]|REV-[A-Z]+)-[^\r\n\u{85}\u{2028}\u{2029}]+\.json$").unwrap()
});
static SOURCE_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i-u)[a-z0-9_./\\-]+\.(?:java|js|jsx|ts|tsx|py|css|html|vue|svelte|c|cc|cpp|cxx|h|hpp|rs|go|rb|php|sh|bash|zsh|fish|ksh|ps1|psm1|bat|cmd|kt|kts|swift|scala|sc|lua|r|dart|cs|vb|fs|fsx|clj|cljs|erl|hrl|ex|exs|sql|pl|pm|groovy|gradle|m|mm|haskell|hs|lhs|f|f90|f95|asm|s)(?:[:\s"'\x60)\]}#,;?]|$)"#).unwrap()
});

fn validate_visual(source: &str, data: &Value, errors: &mut Vec<String>) {
    if !data["problemas"].is_array() {
        errors.push("Revisor visual deve declarar problemas como lista.".into());
    }
    let problems = list(&data["problemas"]);
    for item in problems {
        if !matches!(string(&item["gravidade"]), "P0" | "P1" | "P2" | "P3")
            || !evidence(&item["captura"])
        {
            errors.push("Problema visual exige gravidade P0–P3 e captura.".into());
        }
    }
    if data["verdict"] == "pass" && problems.iter().any(|item| severe(&item["gravidade"])) {
        errors.push("pass não pode conter problemas visuais P0–P2.".into());
    }
    if SOURCE_FILE.is_match(source) {
        errors.push("Revisor visual não pode citar arquivos de código; use capturas.".into());
    }
}

pub(crate) fn report(ctx: &Context, name: &str) -> ToolResult {
    let source = document(ctx, name, "RELATORIO", "json")?;
    let Ok(data) = parse_report(&source) else {
        return Ok(json!({
            "valido": false,
            "volta_ao_sa": true,
            "erros": ["JSON inválido; conteúdo omitido."],
            "avisos": [],
        }));
    };

    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let qa = QA_REPORT.is_match(name);
    let modern = contains(&data, "estado");
    let original = string(&data["verdict"]);
    let verdict = original.to_lowercase();
    let expected = match verdict.as_str() {
        "pass" => Some("ENTREGAR"),
        "concerns" | "fail" => Some("CORRIGIR"),
        "blocked" => Some("PENDENTE"),
        _ => None,
    };
    if expected.is_none() {
        errors.push("verdict deve ser pass, concerns, fail ou blocked.".into());
    }
    if modern {
        if original != verdict {
            errors.push("verdict deve estar em minúsculas.".into());
        }
        if expected.is_none() || expected != data["estado"].as_str() {
            errors.push("Par verdict/estado incoerente.".into());
        }
        if verdict == "concerns" && !qa {
            errors.push("concerns é permitido somente em QA/revisor.".into());
        }
        let reviewed = &data["versao_revisada"];
        if qa && (blank(string(&reviewed["head"])) || blank(string(&reviewed["manifesto_sha256"])))
        {
            errors.push("QA exige versao_revisada com head e manifesto_sha256.".into());
        }
    } else {
        warnings.push("Relatório legado sem estado; campos novos não são exigidos.");
    }

    validate_criteria(&data["criterios"], modern, &mut errors);
    let pass = verdict == "pass";
    let severe_found = validate_findings(&data["achados"], pass, modern, qa, &mut errors);
    let correction = data["rodada"].as_f64().unwrap_or_default().trunc() > 1.0;
    let devolucao = contains(&data, "devolucao");
    if modern && (devolucao || correction && data["papel"] == "SA") {
        validate_responses(&data["respostas_aos_achados"], &mut errors);
    }

    if modern && name.starts_with("RELATORIO-SA-") && (correction || devolucao) {
        let origin = string(&data["devolucao"]["origem"]);
        if blank(origin) {
            errors.push("SA de correção precisa de devolucao.origem.".into());
        } else {
            let original = parse_report(&reference(ctx, origin, "RELATORIO", "json")?)?;
            let expected: HashSet<_> = list(&original["achados"])
                .iter()
                .filter(|item| severe(&item["severidade"]))
                .map(|item| string(&item["id"]))
                .collect();
            let responded: HashSet<_> = list(&data["respostas_aos_achados"])
                .iter()
                .filter(|item| item.is_object())
                .map(|item| string(&item["id"]))
                .collect();
            if expected != responded || expected.contains("") {
                errors.push("respostas_aos_achados deve ter exatamente um item por achado P0–P2 da devolução, com os mesmos ids.".into());
            }
        }
    }
    if name.starts_with("RELATORIO-REV-VISUAL-") {
        validate_visual(&source, &data, &mut errors);
    }

    Ok(json!({
        "valido": errors.is_empty(),
        "verdict": verdict,
        "volta_ao_sa": !pass || severe_found || !errors.is_empty(),
        "erros": errors,
        "avisos": warnings,
    }))
}

const TITLES: [&str; 8] = [
    "contexto",
    "objetivo e escopo",
    "requisitos e prioridades",
    "restricoes e ambiente",
    "autonomia e lacunas",
    "execucao e validacao",
    "criterios de conclusao",
    "entregaveis e evidencias",
];

static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[A-Z][A-Z0-9_]*>").unwrap());
static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^#{1,6}(?-u:\s)+([1-8])[.)](?-u:\s)+(.+?)(?-u:\s)*#*(?-u:\s)*$").unwrap()
});
static JAVA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?-u:\b)java(?-u:\b)").unwrap());
static JAVA_25: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)java[^a-zA-Z0-9_]*25(?-u:\b)").unwrap());
static ROLES_TABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^\s*\|\s*papel\s*\|\s*quem\s*\|").unwrap());
static CP_REFERENCE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:/[^\x60\s|]+/)?BRIEF-CP-[^\x60\s|]+\.md").unwrap());

fn normalize(text: &str) -> String {
    text.nfd()
        .filter(|&c| !is_combining_mark(c))
        .collect::<String>()
        .to_lowercase()
        .replace("**", "")
}

static BLOCK_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^## ([1-8])\. [^\n]*\n").unwrap());
static NEXT_BLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^## [1-8]\.").unwrap());

fn block(text: &str, n: u8) -> &str {
    BLOCK_HEADER
        .captures_iter(text)
        .find(|m| m[1].as_bytes()[0] == b'0' + n)
        .map_or("", |header| {
            let body = &text[header.get(0).unwrap().end()..];
            NEXT_BLOCK
                .find(body)
                .map_or(body, |next| &body[..next.start()])
        })
}

fn brief(ctx: &Context, name: &str) -> ToolResult {
    let text = document(ctx, name, "BRIEF", "md")?;
    validate_brief_text(ctx, name, &text)
}

fn validate_brief_text(ctx: &Context, name: &str, text: &str) -> ToolResult {
    let normalized = normalize(text);
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let placeholder_subject = text
        .replace(
            "`<CAMPO>` não preenchido (placeholders em maiúsculas entre `<>`)",
            "literal de exemplo",
        )
        .replace(
            "`RELATORIO-REV-<TIPO>-<n>[-k].json`",
            "nome de arquivo de exemplo",
        );
    if PLACEHOLDER.is_match(&placeholder_subject) {
        errors.push("Há placeholder em maiúsculas não preenchido.".into());
    }

    if normalized.starts_with("# devolucao")
        || normalized.contains("— devolucao")
        || normalized.contains("## achados a responder")
    {
        for field in [
            "relatorio de origem",
            "pedido original",
            "respostas_aos_achados",
        ] {
            if !normalized.contains(field) {
                errors.push(format!("Devolução exige {field}."));
            }
        }
        if !normalized.contains("achados") {
            errors.push("Devolução precisa dos achados.".into());
        }
        return Ok(json!({
            "valido": errors.is_empty(),
            "erros": errors,
            "avisos": warnings,
            "tipo": "devolucao",
            "blocos": [],
        }));
    }

    let mut headings = Vec::new();
    let mut in_code = false;
    for line in lines(&normalized) {
        if line.trim_start_matches(whitespace).starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if let Some(heading) = HEADING.captures(line).filter(|_| !in_code) {
            let number = heading[1].as_bytes()[0] - b'0';
            headings.push(number);
            let expected = TITLES[usize::from(number) - 1];
            if heading[2].trim_matches(whitespace) != expected {
                errors.push(format!("Título do bloco {number} deve ser {expected}."));
            }
        }
    }
    if headings != [1, 2, 3, 4, 5, 6, 7, 8] {
        errors.push("Declare os oito blocos 1 a 8, uma vez cada e na ordem do padrão.".into());
    }
    if JAVA.is_match(&normalized) && !JAVA_25.is_match(&normalized) {
        errors.push("Quando houver código Java, cite Java 25.".into());
    }

    let modern = [
        "fluxo automatico",
        "contrato de delegacao",
        "entregar",
        "| papel |",
    ]
    .iter()
    .any(|marker| normalized.contains(marker));
    if modern {
        let operational = without_code(&normalized);
        if !writes_table(block(&operational, 4)) {
            errors.push("Declare no bloco 4 a tabela Escrita permitida (Caminho / Quem escreve / O quê), fora de exemplos, com linhas de destinos absolutos.".into());
        }
        let contract = operational.contains("| papel do destinatario |")
            && operational.contains("| quem delega e recebe o retorno |");
        if !contract && !ROLES_TABLE.is_match(&operational) {
            errors.push("Declare a tabela de papéis (ou contrato de delegação SA).".into());
        }
        let conclusion = block(&normalized, 7);
        for state in ["entregar", "corrigir", "pendente"] {
            if !conclusion.contains(state) {
                errors.push(format!("Bloco 7 precisa de {}.", state.to_uppercase()));
            }
        }
        if name.starts_with("BRIEF-SA-") {
            if let Some(cp) = CP_REFERENCE.find(text) {
                let original = reference(ctx, cp.as_str(), "BRIEF", "md")?;
                let requirements = requirements_table(text);
                if requirements.is_empty() || requirements != requirements_table(&original) {
                    errors.push("Tabela de requisitos SA deve ser idêntica à do CP.".into());
                }
            } else {
                errors.push("BRIEF-SA precisa indicar o BRIEF-CP original.".into());
            }
        }
    } else {
        warnings.push("Brief legado: valide também contra os modelos atuais.");
        if !declares_path(&normalized) {
            errors.push("Declare as pastas permitidas para escrita com caminho explícito na declaração ou em sua lista de caminhos.".into());
        }
    }

    Ok(json!({
        "valido": errors.is_empty(),
        "erros": errors,
        "avisos": warnings,
        "blocos": headings,
    }))
}

static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*(`{3,}|~{3,})(.*)$").unwrap());

fn without_code(text: &str) -> String {
    let mut result = String::new();
    let mut fence = None;
    for line in lines(text) {
        if let Some(mark) = FENCE.captures(line) {
            let glyph = mark[1].as_bytes()[0];
            let length = mark[1].len();
            match fence {
                None => fence = Some((glyph, length)),
                Some((start_glyph, start_length))
                    if glyph == start_glyph && length >= start_length && blank(&mark[2]) =>
                {
                    fence = None;
                }
                _ => {}
            }
        } else if fence.is_none() {
            result.push_str(line);
        }
        result.push('\n');
    }
    result
}

static WRITE_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\|\s*caminho\s*\|\s*quem escreve\s*\|\s*o que\s*\|$").unwrap());
static TABLE_SEPARATOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\|[ \t:|\-]+$").unwrap());

fn writes_table(text: &str) -> bool {
    if !text.contains("escrita permitida") {
        return false;
    }

    let mut found = false;
    for line in lines(text)
        .map(|line| line.trim_matches(whitespace))
        .skip_while(|line| !WRITE_HEADER.is_match(line))
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .filter(|line| !TABLE_SEPARATOR.is_match(line))
    {
        let fields: Vec<_> = line.split('|').collect();
        let ["", path, who, what, _] = fields.as_slice() else {
            return false;
        };

        let mut path = path.trim_matches(whitespace);
        path = path.strip_prefix('`').unwrap_or(path);
        path = path.strip_suffix('`').unwrap_or(path);
        if !Path::new(path).is_absolute() || path.contains('\0') || blank(who) || blank(what) {
            return false;
        }
        found = true;
    }
    found
}

static REQUIREMENTS_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\|\s*Id\s*\|.*$").unwrap());

fn requirements_table(text: &str) -> Vec<&str> {
    lines(block(text, 3))
        .map(|line| line.trim_matches(whitespace))
        .skip_while(|line| !REQUIREMENTS_HEADER.is_match(line))
        .skip(1)
        .take_while(|line| line.starts_with('|'))
        .filter(|line| !REQUIREMENTS_HEADER.is_match(line) && !TABLE_SEPARATOR.is_match(line))
        .collect()
}

static WRITE_DECLARATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(escrita\s+permitida|pastas?\s+permitidas?|permitid[ao][^\r\n]{0,60}?escrev\w*|escrev\w*[^\r\n]{0,80}?somente|somente[^\r\n]{0,80}?escrev\w*)\b").unwrap()
});
static PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:^|[\s\x60"'(])/[^\s\x60"'<>),;]+"#).unwrap());
static PATH_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^\s*(?:[-*+]\s+)?[\x60"']?/[^\s\x60"'<>),;]+.*$"#).unwrap());

fn declares_path(text: &str) -> bool {
    let lines: Vec<&str> = lines(text).collect();
    let mut in_code = false;
    for (index, line) in lines.iter().enumerate() {
        if line.trim_start_matches(whitespace).starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if let Some(declaration) = WRITE_DECLARATION.find(line).filter(|_| !in_code)
            && (PATH.is_match(&line[declaration.end()..])
                || lines[index + 1..]
                    .iter()
                    .take_while(|line| PATH_LINE.is_match(line))
                    .any(|line| PATH.is_match(line)))
        {
            return true;
        }
    }
    false
}

static REVIEWER_REQUIRED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^sim(?:\b.*)?$").unwrap());

pub(crate) fn check_reservation(ctx: &Context, name: &str, profile: &Value) -> Result<(), String> {
    let text = document(ctx, name, "BRIEF", "md")?;
    let mut check = validate_brief_text(ctx, name, &text)?;
    crate::attach_contract(ctx, &mut check);
    if check["valido"] != true {
        return Err(format!(
            "Brief inválido. Corrija antes de reservar. {}",
            check["erros"]
        ));
    }
    if name.starts_with("BRIEF-CP-") {
        let result = reviewer_config(&text, profile);
        if result["estado"] != "ENTREGAR" {
            return Err(format!(
                "Configure os revisores exigidos antes de reservar. {}",
                result["faltam_configurar"]
            ));
        }
    }
    Ok(())
}

fn reviewers(ctx: &Context, name: &str) -> ToolResult {
    if !name.starts_with("BRIEF-CP-") {
        return Err("revisores_exigidos exige BRIEF-CP.".into());
    }
    let text = document(ctx, name, "BRIEF", "md")?;
    let mut check = validate_brief_text(ctx, name, &text)?;
    crate::attach_contract(ctx, &mut check);
    let mut result = reviewer_config(&text, &profile(ctx)?);
    if check["valido"] != true {
        result["estado"] = json!("PENDENTE");
        result["erros"] = check["erros"].clone();
    }
    Ok(result)
}

fn reviewer_config(text: &str, profile: &Value) -> Value {
    let source = without_code(&normalize(text));
    let mut required = Vec::new();
    let mut missing = Vec::new();
    let mut configured = Map::new();
    for line in lines(block(&source, 3))
        .map(|line| line.trim_matches(whitespace))
        .skip_while(|line| !line.starts_with("| revisor |"))
        .skip(1)
    {
        let mut fields = line.split('|');
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some(""), Some(kind), Some(required_field), Some(_))
                if REVIEWER_REQUIRED.is_match(required_field.trim_matches(whitespace)) =>
            {
                let role = match kind.trim_matches(whitespace) {
                    "visual" | "critico visual" => "REVISOR-VISUAL",
                    "performance" => "REVISOR-PERFORMANCE",
                    "seguranca" => "REVISOR-SEGURANCA",
                    "acessibilidade" => "REVISOR-ACESSIBILIDADE",
                    _ => continue,
                };
                required.push(role);
                let configuration = profile[role].as_object().cloned().unwrap_or_default();
                let configuration = Value::Object(configuration);
                if provider(string(&configuration["cli"])).is_none()
                    || blank(string(&configuration["modelo"]))
                {
                    missing.push(role);
                }
                configured.insert(role.into(), configuration);
            }
            _ => {}
        }
    }
    json!({
        "exigidos": required,
        "configurados": configured,
        "faltam_configurar": missing,
        "estado": if missing.is_empty() { "ENTREGAR" } else { "PENDENTE" },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context() -> (tempfile::TempDir, Context) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().canonicalize().unwrap();
        let default_path = path.join("default.toml");
        fs::write(&default_path, "").unwrap();
        let ctx = Context {
            pasta: path.clone(),
            raiz_repositorios: path,
            modelos: None,
            perfil_padrao: Some(default_path),
        };
        (directory, ctx)
    }

    #[test]
    fn profile_merges_sections_and_enforces_limit_types() {
        let (_directory, ctx) = context();
        fs::write(
            ctx.perfil_padrao.as_deref().unwrap(),
            "[LE]\ncli = 'codex' # padrão\nmodelo = \"exemplo#modelo\"\n[limites]\ncorrecoes_le = 3",
        )
        .unwrap();
        let local = ctx.pasta.join("papeis.toml");
        fs::write(
            &local,
            "[LE]\nsubagentes = true\n[limites]\nreserva_prazo_segundos = 0",
        )
        .unwrap();

        let data = profile(&ctx).unwrap();
        assert_eq!(data["LE"]["modelo"], "exemplo#modelo");
        assert_eq!(data["LE"]["subagentes"], true);
        assert_eq!(limits(&data).unwrap()["reserva_prazo_segundos"], 0);

        fs::write(&local, "[limites]\ncorrecoes_le = 0").unwrap();
        assert_eq!(
            profile(&ctx).unwrap_err(),
            "Informe um limite inteiro no intervalo permitido. Prazo e orçamento aceitam zero.",
        );
    }

    #[test]
    fn report_rejects_duplicate_keys_in_nested_objects() {
        let (_directory, ctx) = context();
        let name = "RELATORIO-SA-1.json";
        fs::write(
            ctx.pasta.join(name),
            r#"{"verdict":"pass","criterios":[{"evidencia":"um","evidencia":"dois"}]}"#,
        )
        .unwrap();
        let result = report(&ctx, name).unwrap();
        assert_eq!(result["valido"], false);
        assert_eq!(result["volta_ao_sa"], true);
        assert_eq!(result["erros"], json!(["JSON inválido; conteúdo omitido."]));
    }

    #[test]
    fn aesthetic_findings_need_concrete_feedback_and_evidence() {
        let (_dir, ctx) = context();
        let name = "RELATORIO-QA1-1.json";
        let mut data = json!({"verdict":"pass","criterios":[{"evidencia":"captura de teste"}],
        "achados":[{"categoria":"estetica","severidade":"P3","onde":"grade móvel",
        "evidencia":"distância entre rótulo e valor varia","captura":"mobile.png",
        "impacto":"dificulta a leitura", "correcao":"padronizar intervalo em 6px","reteste":"comparar as duas linhas a 360px"}]});
        fs::write(ctx.pasta.join(name), data.to_string()).unwrap();
        let valid = report(&ctx, name).unwrap();
        assert_eq!(valid["valido"], true, "{valid}");
        data["achados"][0]["correcao"] = json!("");
        fs::write(ctx.pasta.join(name), data.to_string()).unwrap();
        assert_eq!(report(&ctx, name).unwrap()["valido"], false);
    }

    #[test]
    fn report_flags_visual_source_and_severe_findings() {
        let (_directory, ctx) = context();
        let name = "RELATORIO-REV-VISUAL-1.json";
        fs::write(
            ctx.pasta.join(name),
            serde_json::to_vec(&json!({
                "verdict": "pass",
                "criterios": [{"evidencia":"Linha em App.TSX:12"}],
                "achados": [{"severidade":"p2","onde":"painel","evidencia":"Captura"}],
                "problemas": [{"gravidade":"P2","captura":"painel.png"}],
            }))
            .unwrap(),
        )
        .unwrap();
        let result = report(&ctx, name).unwrap();
        assert_eq!(result["valido"], false);
        assert_eq!(result["volta_ao_sa"], true);
        assert_eq!(
            result["erros"],
            json!([
                "pass não pode conter problemas visuais P0–P2.",
                "Revisor visual não pode citar arquivos de código; use capturas.",
            ]),
        );
    }

    #[test]
    fn brief_rejects_write_permissions_only_in_code_examples() {
        let (_directory, ctx) = context();
        let name = "BRIEF-CP-1.md";
        let full = r#"# Trabalho
| Papel | Quem |
## 1. Contexto
## 2. Objetivo e escopo
## 3. Requisitos e prioridades
## 4. Restrições e ambiente
**Escrita permitida**
| Caminho | Quem escreve | O quê |
| --- | --- | --- |
| /repo | SA | Testes |
## 5. Autonomia e lacunas
## 6. Execução e validação
## 7. Critérios de conclusão
ENTREGAR CORRIGIR PENDENTE
## 8. Entregáveis e evidências
"#;
        fs::write(ctx.pasta.join(name), full).unwrap();
        assert_eq!(brief(&ctx, name).unwrap()["valido"], true);

        let example = full
            .replace("**Escrita permitida**", "~~~md\n**Escrita permitida**")
            .replace("## 5.", "~~~\n## 5.");
        fs::write(ctx.pasta.join(name), example).unwrap();
        let result = brief(&ctx, name).unwrap();
        assert_eq!(result["valido"], false);
        assert_eq!(result["erros"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn brief_checks_java_version_in_the_complete_document() {
        let (_directory, ctx) = context();
        let name = "BRIEF-CP-1.md";
        let path = ctx.pasta.join(name);
        let error = json!("Quando houver código Java, cite Java 25.");
        fs::write(&path, "Compile o arquivo App.java com Java 21.").unwrap();
        assert!(
            brief(&ctx, name).unwrap()["erros"]
                .as_array()
                .unwrap()
                .contains(&error)
        );
        fs::write(&path, "Compile o arquivo App.java com **Java 25**.").unwrap();
        assert!(
            !brief(&ctx, name).unwrap()["erros"]
                .as_array()
                .unwrap()
                .contains(&error)
        );
    }

    #[test]
    fn reviewers_check_config_only_for_required_roles_in_block_three() {
        let (_directory, ctx) = context();
        fs::write(
            ctx.pasta.join("papeis.toml"),
            "[REVISOR-VISUAL]\ncli = 'agy'\nmodelo = 'rev'",
        )
        .unwrap();
        let name = "BRIEF-CP-1.md";
        fs::write(ctx.pasta.join(name), "## 3. Requisitos e prioridades\n| Revisor | Exigido |\n| Crítico visual | **Sim**, frontend |\n| Segurança | sim |\n| Performance | não |\n## 4. Restrições e ambiente\n| Acessibilidade | sim |\n").unwrap();
        let result = reviewers(&ctx, name).unwrap();
        assert_eq!(
            result["exigidos"],
            json!(["REVISOR-VISUAL", "REVISOR-SEGURANCA"])
        );
        assert_eq!(result["faltam_configurar"], json!(["REVISOR-SEGURANCA"]));
        assert_eq!(result["estado"], "PENDENTE");
    }

    #[cfg(unix)]
    #[test]
    fn report_rejects_symlinks_and_paths_outside_the_flow() {
        use std::os::unix::fs::symlink;
        let (_directory, ctx) = context();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let name = "RELATORIO-SA-1.json";
        symlink(outside.path(), ctx.pasta.join(name)).unwrap();
        assert_eq!(report(&ctx, name).unwrap_err(), SYMLINK_ERROR);
        assert_eq!(
            report(&ctx, "../RELATORIO-SA-1.json").unwrap_err(),
            "Nome fora do padrão RELATORIO-*.json na pasta do fluxo.",
        );
    }
}
