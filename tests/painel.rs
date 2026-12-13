use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Panel {
    process: Child,
    host: String,
    origin: String,
    csrf: String,
}

struct Reply {
    status: u16,
    headers: String,
    body: String,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("{}", self.body))
    }
}

impl Panel {
    fn start(root: &Path) -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_orquestrador"))
            .arg("painel")
            .arg("--pasta")
            .arg(root.join("fluxo"))
            .arg("--perfil-padrao")
            .arg(root.join("base.toml"))
            .env_clear()
            .env("HOME", root.join("home"))
            .env("PATH", root.join("bin"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        BufReader::new(process.stdout.take().unwrap())
            .read_line(&mut address)
            .unwrap();
        let origin = address.trim().to_owned();
        let host = origin
            .strip_prefix("http://127.0.0.1:")
            .map(|port| format!("127.0.0.1:{port}"))
            .unwrap_or_else(|| panic!("Endereço inválido: {origin:?}"));
        let mut server = Self {
            process,
            host,
            origin,
            csrf: String::new(),
        };
        let reply = server.request("GET", "/api/painel", None, &[], None);
        assert_eq!(reply.status, 200, "{}", reply.body);
        server.csrf = reply.json()["csrf"].as_str().unwrap().into();
        server
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        host: Option<&str>,
        headers: &[(&str, &str)],
        data: Option<&Value>,
    ) -> Reply {
        let mut socket = TcpStream::connect(&self.host).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(15)))
            .unwrap();
        write!(
            socket,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            host.unwrap_or(&self.host)
        )
        .unwrap();
        for (key, value) in headers {
            write!(socket, "{key}: {value}\r\n").unwrap();
        }
        if let Some(value) = data {
            let body = value.to_string();
            write!(
                socket,
                "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        } else {
            socket.write_all(b"\r\n").unwrap();
        }
        let mut message = String::new();
        socket.read_to_string(&mut message).unwrap();
        let (headers, body) = message.split_once("\r\n\r\n").unwrap();
        let status = headers
            .split_ascii_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        Reply {
            status,
            headers: headers.into(),
            body: body.into(),
        }
    }

    fn get(&self, path: &str) -> Reply {
        self.request("GET", path, None, &[], None)
    }

    fn post(&self, path: &str, data: &Value) -> Reply {
        self.mutate("POST", path, data)
    }

    fn mutate(&self, method: &str, path: &str, data: &Value) -> Reply {
        self.request(
            method,
            path,
            None,
            &[("Origin", &self.origin), ("X-CSRF-Token", &self.csrf)],
            Some(data),
        )
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn setup(root: &Path) -> String {
    for name in ["fluxo", "bin", "home"] {
        fs::create_dir(root.join(name)).unwrap();
    }
    let agy = root.join("bin/agy");
    fs::write(&agy, "#!/bin/sh\n[ \"$1\" = models ] || exit 4\nprintf 'um\\tModelo um\\ndois\\tModelo dois\\n'\n").unwrap();
    fs::set_permissions(&agy, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(root.join("base.toml"), "[LE]\ncli = 'agy'\nmodelo = 'um'\nsubagentes = true\n[QA1]\ncli = 'agy'\nmodelo = 'dois'\n").unwrap();
    let source = "# registro externo\n[LE]\nmodelo = 'um' # comentário\ncamada = 'preservar'\n[SA]\nmodo = 'subagente-do-LE'\n[exterior]\nchave = 'dado privado do fluxo'\n";
    fs::write(root.join("fluxo/papeis.toml"), source).unwrap();
    source.into()
}

fn candidate(id: &str, model: &str, weight: u32, cost: Option<f64>) -> Value {
    json!({
        "id": id, "cli": "agy", "modelo": model, "esforco": "",
        "peso": weight, "prioridade": 1, "custo_relativo": cost,
    })
}

#[test]
fn panel_protects_local_requests_persists_profiles_and_applies_with_backup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let original = setup(root);
    let server = Panel::start(root);
    let page = server.get("/");
    assert_eq!(page.status, 200);
    assert!(
        page.headers
            .to_lowercase()
            .contains("content-security-policy:")
    );
    assert_eq!(
        server
            .request("GET", "/api/painel", Some("outro.test"), &[], None)
            .status,
        403
    );
    assert_eq!(
        server
            .request(
                "GET",
                "/api/painel",
                None,
                &[("Origin", "https://outro.test")],
                None
            )
            .status,
        403
    );
    assert_eq!(
        server
            .request(
                "PUT",
                "/api/perfil",
                None,
                &[("Origin", &server.origin)],
                Some(&json!({}))
            )
            .status,
        403
    );
    assert_eq!(
        server
            .request(
                "PUT",
                "/api/perfil",
                None,
                &[("X-CSRF-Token", &server.csrf)],
                Some(&json!({}))
            )
            .status,
        403
    );

    let bootstrap = server.get("/api/painel");
    assert!(!bootstrap.body.contains("dado privado do fluxo"));
    let mut profile = bootstrap.json()["perfil"].clone();
    assert_eq!(
        profile["papeis"]["LE"]["candidatos"][0]["custo_relativo"],
        Value::Null
    );
    profile["papeis"]["LE"]["candidatos"] = json!([
        candidate("a", "um", 25, None),
        candidate("b", "dois", 75, Some(0.5))
    ]);
    let reply = server.mutate("PUT", "/api/perfil", &json!({"perfil": profile}));
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(
        fs::read_to_string(root.join("fluxo/papeis.toml")).unwrap(),
        original
    );
    let preview = server.post(
        "/api/previa",
        &json!({"papel": "LE", "perfil": profile, "amostra": 55}),
    );
    assert_eq!(preview.status, 200, "{}", preview.body);
    assert_eq!(preview.json()["candidato"]["id"], "b");

    profile["papeis"]["LE"]["estrategia"] = json!("prioridade");
    let preview = server.post("/api/previa", &json!({"papel": "LE", "perfil": profile}));
    assert_eq!(preview.json()["candidato"]["id"], "a");
    assert!(
        preview.json()["motivo"]
            .as_str()
            .unwrap()
            .contains("desconhecido")
    );

    profile["papeis"]["LE"]["fixado"] = json!("b");
    profile["papeis"]["LE"]["candidatos"][1]["modelo"] = json!("ausente");
    let preview = server.post("/api/previa", &json!({"papel": "LE", "perfil": profile}));
    assert_eq!(preview.status, 200, "{}", preview.body);
    assert_eq!(preview.json()["candidato"], Value::Null);
    assert_eq!(preview.json()["indisponiveis"][0]["id"], "b");
    profile["papeis"]["LE"]["candidatos"][1]["modelo"] = json!("dois");
    let wrong = server.post(
        "/api/aplicar",
        &json!({"perfil": profile, "escolhas": {"LE": "a", "QA1": "atual"}}),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);

    let apply = server.post(
        "/api/aplicar",
        &json!({"perfil": profile, "escolhas": {"QA1": "atual"}}),
    );
    assert_eq!(apply.status, 200, "{}", apply.body);
    let published = fs::read_to_string(root.join("fluxo/papeis.toml")).unwrap();
    assert!(published.contains("modelo = \"dois\" # comentário"));
    for original_line in [
        "# registro externo",
        "camada = 'preservar'",
        "chave = 'dado privado do fluxo'",
    ] {
        assert!(published.contains(original_line));
    }
    let applied = apply.json();
    assert_eq!(
        fs::read_to_string(applied["backup"].as_str().unwrap()).unwrap(),
        original
    );
    let db = root.join("fluxo/.orquestrador/painel.sqlite3");
    assert_eq!(&fs::read(db).unwrap()[..16], b"SQLite format 3\0");

    fs::remove_file(root.join("fluxo/papeis.toml")).unwrap();
    symlink(root.join("base.toml"), root.join("fluxo/papeis.toml")).unwrap();
    let rejected = server.post(
        "/api/aplicar",
        &json!({"perfil": profile, "escolhas": {"QA1": "atual"}}),
    );
    assert_eq!(rejected.status, 422, "{}", rejected.body);
    assert!(
        fs::symlink_metadata(root.join("fluxo/papeis.toml"))
            .unwrap()
            .file_type()
            .is_symlink()
    );

    drop(server);
    let restarted = Panel::start(root);
    let reloaded = restarted.get("/api/painel").json();
    assert_eq!(
        reloaded["perfil"]["papeis"]["LE"]["estrategia"],
        "ponderada"
    );
    assert_eq!(
        reloaded["perfil"]["papeis"]["LE"]["candidatos"][1]["id"],
        "b"
    );

    let profile_path = root.join("fluxo/papeis.toml");
    fs::remove_file(&profile_path).unwrap();
    let created = restarted.post(
        "/api/aplicar",
        &json!({"perfil": profile, "escolhas": {"QA1": "atual"}}),
    );
    assert_eq!(created.status, 200, "{}", created.body);
    assert_eq!(created.json()["backup"], Value::Null);
    assert_eq!(fs::metadata(profile_path).unwrap().nlink(), 1);
}

fn setup_executions(root: &Path) {
    setup(root);
    fs::write(
        root.join("base.toml"),
        "[LE]\ncli = 'codex'\nmodelo = 'alpha'\nesforco = 'high'\n[limites]\ndelegados_simultaneos = 1\nreserva_prazo_segundos = 5\n",
    )
    .unwrap();
    fs::remove_file(root.join("fluxo/papeis.toml")).unwrap();
    let codex = root.join("bin/codex");
    fs::write(
        &codex,
        r#"#!/bin/sh
case "$1" in
  app-server)
    if [ -e "$HOME/atrasar-catalogo" ]; then
      printf 'iniciado\n' > "$HOME/atualizando"
      /bin/sleep 2
    fi
    IFS= read -r request || exit 10
    printf '%s\n' '{"id":1,"result":{}}'
    IFS= read -r request || exit 11
    IFS= read -r request || exit 12
    printf '%s\n' '{"id":2,"result":{"data":[{"model":"alpha","supportedReasoningEfforts":[{"reasoningEffort":"high"}]},{"model":"beta","supportedReasoningEfforts":[{"reasoningEffort":"high"}]}]}}'
    ;;
  exec)
    shift
    args="$*"
    case "$args" in *'--model alpha'*) ;; *) exit 13 ;; esac
    case "$args" in *'model_reasoning_effort="high"'*) ;; *) exit 14 ;; esac
    case "$args" in *'TAREFA-PRIVADA'*) exit 15 ;; esac
    prompt=$(/bin/cat)
    printf 'iniciada\n' >> "$HOME/iniciadas"
    case "$prompt" in
      TAREFA-PRIVADA-lenta) /bin/sleep 10 ;;
      TAREFA-PRIVADA-falha) printf 'SEGREDO-STDERR\n' >&2; exit 16 ;;
      TAREFA-PRIVADA-sucesso) ;;
      *) exit 17 ;;
    esac
    printf '%s\n' '{"type":"item.completed","item":{"type":"agent_message","text":"resposta fixture"}}' '{"type":"turn.completed","usage":{"input_tokens":10,"cached_input_tokens":2,"output_tokens":3,"cost_usd":0.012}}'
    ;;
  *) exit 18 ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(codex, fs::Permissions::from_mode(0o700)).unwrap();
}

fn await_until(mut condition: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(12);
    while !condition() {
        assert!(
            std::time::Instant::now() < deadline,
            "Condição não atingida."
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn execution_preview(server: &Panel) -> Value {
    let reply = server.post("/api/execucoes/previa", &json!({"papel":"LE"}));
    assert_eq!(reply.status, 200, "{}", reply.body);
    let preview = reply.json();
    assert_eq!(preview["candidato"]["modelo"], "alpha");
    assert_eq!(preview["candidato"]["esforco"], "high");
    preview
}

fn execution_path(execution: &Value) -> String {
    format!("/api/execucoes/{}", execution["id"].as_str().unwrap())
}

#[test]
fn panel_executes_confirmed_model_once_and_recovers_history() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    setup_executions(root);
    let server = Panel::start(root);
    let initial = server.get("/api/painel");
    let mut profile = initial.json()["perfil"].clone();
    assert_eq!(
        server
            .post(
                "/api/execucoes",
                &json!({"tarefa":"x", "confirmacao": "invalida"})
            )
            .status,
        422,
    );
    let stale = execution_preview(&server);
    profile["papeis"]["LE"]["candidatos"][0]["modelo"] = json!("beta");
    assert_eq!(
        server
            .mutate("PUT", "/api/perfil", &json!({"perfil":profile}))
            .status,
        200
    );
    assert_eq!(
        server
            .post(
                "/api/execucoes",
                &json!({"tarefa":"x", "confirmacao":stale["confirmacao"]})
            )
            .status,
        422
    );

    profile["papeis"]["LE"]["candidatos"][0]["modelo"] = json!("alpha");
    profile["papeis"]["LE"]["fixado"] = json!("atual");
    assert_eq!(
        server
            .mutate("PUT", "/api/perfil", &json!({"perfil":profile}))
            .status,
        200
    );
    assert_eq!(
        server
            .post(
                "/api/execucoes/previa",
                &json!({"papel":"LE", "candidato_id":"outro"})
            )
            .status,
        422
    );
    let preview = execution_preview(&server);
    let submit = json!({"tarefa":"TAREFA-PRIVADA-sucesso", "confirmacao":preview["confirmacao"]});
    assert_eq!(
        server
            .request(
                "POST",
                "/api/execucoes",
                None,
                &[("Origin", &server.origin)],
                Some(&submit)
            )
            .status,
        403,
    );
    let [first, second] = std::thread::scope(|scope| {
        let first = scope.spawn(|| server.post("/api/execucoes", &submit));
        let second = scope.spawn(|| server.post("/api/execucoes", &submit));
        [first.join().unwrap(), second.join().unwrap()]
    });
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(second.status, 200, "{}", second.body);
    assert_eq!(
        first.json()["execucao"]["id"],
        second.json()["execucao"]["id"]
    );
    let path = execution_path(&first.json()["execucao"]);
    await_until(|| server.get(&path).json()["execucao"]["estado"] == "concluida");
    let detail = server.get(&path).json()["execucao"].clone();
    assert_eq!(detail["resultado"], "resposta fixture");
    assert_eq!(detail["tokens_entrada"], 10);
    assert_eq!(detail["tokens_entrada_cache"], 2);
    assert_eq!(detail["tokens_saida"], 3);
    assert_eq!(detail["custo_usd"], 0.012);
    let report = server.get("/api/metricas");
    assert_eq!(report.status, 200);
    assert_eq!(report.json()["totais"]["tokens_entrada"]["valor"], 10);
    assert!(!report.body.contains("resposta fixture"));
    let rate = format!("{path}/avaliar");
    assert_eq!(
        server
            .request(
                "POST",
                &rate,
                None,
                &[("Origin", &server.origin)],
                Some(&json!({"aprovada":true}))
            )
            .status,
        403
    );
    for approved in [false, true] {
        assert_eq!(
            server.post(&rate, &json!({"aprovada":approved})).status,
            200
        );
        assert_eq!(server.get(&path).json()["avaliacao"], approved);
    }
    let report = server.get("/api/metricas").json();
    assert_eq!(report["totais"]["avaliacoes"]["aprovadas"], 1);
    assert_eq!(report["totais"]["avaliacoes"]["reprovadas"], 0);
    assert_eq!(report["grupos"][0]["modelo"], "alpha");

    assert!(detail["duracao_ms"].as_u64().is_some());
    assert_eq!(
        fs::read_to_string(root.join("home/iniciadas")).unwrap(),
        "iniciada\n"
    );
    let limited = execution_preview(&server);
    profile["limites"]["orcamento_tokens"] = json!(13);
    assert_eq!(
        server
            .mutate("PUT", "/api/perfil", &json!({"perfil":profile}))
            .status,
        200
    );
    let blocked = server.post(
        "/api/execucoes",
        &json!({"tarefa":"TAREFA-PRIVADA-sucesso","confirmacao":limited["confirmacao"]}),
    );
    assert_eq!(blocked.status, 422, "{}", blocked.body);

    let db_path = root.join("fluxo/.orquestrador/painel.sqlite3");
    let stored = fs::read(&db_path).unwrap();
    assert!(!stored.windows(14).any(|part| part == b"TAREFA-PRIVADA"));
    assert!(
        !stored
            .windows(64)
            .any(|part| part == preview["confirmacao"].as_str().unwrap().as_bytes())
    );
    drop(server);

    let db = rusqlite::Connection::open(&db_path).unwrap();
    let inserted = db.execute(
        "INSERT INTO execucoes(id, confirmacao_hash, papel, candidato, estado, criada_em, iniciada_em)
         SELECT ?1, 'fixture-restart', papel, candidato, 'executando', criada_em, iniciada_em
         FROM execucoes WHERE id=?2",
        rusqlite::params!["f".repeat(64), detail["id"].as_str().unwrap()],
    ).unwrap();
    assert_eq!(inserted, 1);
    drop(db);
    let restarted = Panel::start(root);
    let history = restarted.get("/api/execucoes").json();
    assert_eq!(history["execucoes"][0]["estado"], "interrompida");
    assert_eq!(history["execucoes"][1]["estado"], "concluida");
    assert!(history["execucoes"][1].get("resultado").is_none());
    assert_eq!(restarted.get(&path).json()["execucao"], detail);
    assert_eq!(
        restarted.post("/api/execucoes", &submit).json()["execucao"],
        detail
    );
    assert_eq!(
        fs::read_to_string(root.join("home/iniciadas")).unwrap(),
        "iniciada\n"
    );
}

#[test]
fn panel_stays_responsive_during_execution_and_refresh_and_can_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    setup_executions(root);
    let server = Panel::start(root);
    let preview = execution_preview(&server);
    let submit = json!({"tarefa":"TAREFA-PRIVADA-lenta", "confirmacao":preview["confirmacao"]});
    let started = server.post("/api/execucoes", &submit);
    assert_eq!(started.status, 200, "{}", started.body);
    let path = execution_path(&started.json()["execucao"]);
    await_until(|| root.join("home/iniciadas").exists());
    let other = execution_preview(&server);
    let submit_other = json!({"tarefa":"TAREFA-PRIVADA-falha", "confirmacao":other["confirmacao"]});
    assert_eq!(server.post("/api/execucoes", &submit_other).status, 409);

    fs::write(root.join("home/atrasar-catalogo"), []).unwrap();
    std::thread::scope(|scope| {
        let refreshing = scope.spawn(|| server.post("/api/catalogo/atualizar", &json!({})));
        await_until(|| root.join("home/atualizando").exists());
        assert_eq!(
            server.post("/api/catalogo/atualizar", &json!({})).status,
            409
        );
        let pending = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    for route in ["/", "/app.js", "/app.css", "/api/painel", "/api/execucoes"] {
                        assert_eq!(server.get(route).status, 200, "{route}");
                    }
                })
            })
            .collect::<Vec<_>>();
        for requests in pending {
            requests.join().unwrap();
        }
        assert!(
            !refreshing.is_finished(),
            "A leitura aguardou a atualização do catálogo."
        );
        let cancel = server.post(&format!("{path}/cancelar"), &json!({}));
        assert_eq!(cancel.status, 200, "{}", cancel.body);
        await_until(|| server.get(&path).json()["execucao"]["estado"] == "cancelada");
        assert_eq!(refreshing.join().unwrap().status, 200);
    });
    let failed = server.post("/api/execucoes", &submit_other);
    assert_eq!(failed.status, 200, "{}", failed.body);
    let failed_path = execution_path(&failed.json()["execucao"]);
    await_until(|| server.get(&failed_path).json()["execucao"]["estado"] == "falhou");
    let failed = server.get(&failed_path);
    assert_eq!(failed.json()["execucao"]["erro_codigo"], "provider_failed");
    assert!(!failed.body.contains("SEGREDO-STDERR"));
    assert!(!failed.body.contains("TAREFA-PRIVADA"));
}

#[test]
fn quality_is_private_and_the_same_task_can_be_compared() {
    let temp = tempfile::tempdir().unwrap();
    setup(temp.path());
    let server = Panel::start(temp.path());
    let url = "/api/qualidade";
    let mut trial = json!({"tarefa":"painel","modo":"direto","aceita":true,"funcional":9,"estetica":8.5,
 "usabilidade":8,"minutos_usuario":null,"intervencoes_usuario":0,"rodadas_agente":1,
 "tokens_externos":1700,"tokens_retrabalho":0,"execucoes":[],"observacoes":"Conferido a 360px"});
    assert_eq!(
        server
            .request(
                "POST",
                url,
                None,
                &[("Origin", &server.origin)],
                Some(&trial)
            )
            .status,
        403
    );
    let direct = server.post(url, &trial);
    assert_eq!(direct.status, 200, "{}", direct.body);
    assert_eq!(direct.json()["qualidade"], 8.5);
    trial["modo"] = json!("orquestrado");
    trial["tokens_externos"] = Value::Null;
    let unknown = server.post(url, &trial).json();
    assert!(unknown["tokens"].is_null() && unknown["pontos_por_mil"].is_null());
    assert_eq!(
        server.get(url).json()["entregas"].as_array().unwrap().len(),
        2
    );
    trial["estetica"] = json!(11);
    assert_eq!(server.post(url, &trial).status, 422);
}
