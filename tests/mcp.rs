use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Server {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Server {
    fn new(path: &Path) -> Self {
        Self::start(path, Command::new(env!("CARGO_BIN_EXE_orquestrador")))
    }
    fn start(path: &Path, mut command: Command) -> Self {
        let mut process = command
            .arg("--pasta")
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: process.stdin.take().unwrap(),
            output: BufReader::new(process.stdout.take().unwrap()),
            process,
        }
    }

    fn send(&mut self, request: Value) {
        writeln!(self.input, "{request}").unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }

    fn request(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let response = self.receive();
        assert_eq!(response["id"], id);
        response
    }

    fn call(&mut self, name: &str, args: Value) -> Value {
        self.request(8, "tools/call", json!({"name": name, "arguments": args}))["result"].clone()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn content(result: &Value) -> Value {
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

fn reservation(correlation: &str) -> Value {
    json!({
        "ciclo": "001-correcao", "papel": "QA1", "brief": "BRIEF-QA1-1.md",
        "correlacao": correlation, "pid": std::process::id()
    })
}

#[test]
fn negotiates_stdio_and_advertises_the_reference_catalog() {
    let flow = tempfile::tempdir().unwrap();
    let mut server = Server::new(flow.path());
    let handshake = server.request(1, "initialize", json!({
        "protocolVersion": "2025-06-18", "clientInfo": {"name": "test", "version": "1"}, "capabilities": {}
    }));
    assert_eq!(handshake["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        handshake["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    server.send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    assert_eq!(server.request(2, "ping", json!({}))["result"], json!({}));
    let tools: Value = serde_json::from_str(include_str!("../referencia/tools.json")).unwrap();
    assert_eq!(
        server.request(3, "tools/list", json!({}))["result"]["tools"],
        tools
    );
    assert_eq!(
        server.request(4, "resources/templates/list", json!({}))["result"],
        json!({"resourceTemplates": []})
    );
    assert_eq!(
        server.request(5, "tools/call", json!({"name": "desconhecida"}))["error"]["code"],
        -32602
    );
    let invalid = server.call("fluxo_estado", json!({"inesperado": true}));
    assert_eq!(invalid["isError"], true);

    server.input.write_all(b"\xff\n").unwrap();
    assert_eq!(server.receive()["error"]["code"], -32700);
    assert_eq!(server.request(6, "ping", json!({}))["result"], json!({}));
}

#[test]
fn serializes_interprocess_reservations_and_repairs_partial_events() {
    let flow = tempfile::tempdir().unwrap();
    fs::write(flow.path().join("BRIEF-QA1-1.md"), VALID_BRIEF).unwrap();
    fs::write(flow.path().join("BRIEF-CP-001-teste.md"), "CP").unwrap();
    let mut first = Server::new(flow.path());
    let mut second = Server::new(flow.path());
    first.request(1, "initialize", json!({"protocolVersion": "2025-11-25"}));
    second.request(1, "initialize", json!({"protocolVersion": "2025-11-25"}));
    for (server, corr) in [(&mut first, "um"), (&mut second, "dois")] {
        server.send(json!({
            "jsonrpc": "2.0", "id": 4, "method": "tools/call",
            "params": {"name": "delegado_reservar", "arguments": reservation(corr)}
        }));
    }
    let results = [first.receive(), second.receive()];
    let winner = results
        .iter()
        .find(|response| response["result"]["isError"] == false)
        .unwrap();
    assert_eq!(
        results
            .iter()
            .filter(|r| r["result"]["isError"] == false)
            .count(),
        1
    );
    let before = content(&winner["result"]);
    let correlation = before["reserva"]["correlacao"].as_str().unwrap();
    assert_eq!(before["reserva"]["ciclo"], "1");

    let dir = flow.path().join(".orquestrador");
    let journal = dir.join("eventos.jsonl");
    let line = fs::read(&journal).unwrap();
    fs::write(&journal, &line[..line.len() / 2]).unwrap();
    let resumed = content(&second.call("delegado_reservar", reservation(correlation)));
    assert_eq!(resumed, before);
    let repaired: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    assert_eq!(repaired["sequencia"], 1);
    assert_eq!(repaired["correlacao"], correlation);

    let premature = first.call(
        "delegado_liberar",
        json!({
            "correlacao": correlation, "motivo": "tentar recuperar", "recuperar": true
        }),
    );
    assert_eq!(premature["isError"], true);
    let released = content(&first.call(
        "delegado_liberar",
        json!({
            "correlacao": correlation, "motivo": "análise concluída"
        }),
    ));
    assert_eq!(released["reserva"]["ativa"], false);
    let status = content(&second.call("fluxo_estado", json!({})));
    assert_eq!(status["ciclos"][0]["id"], "001-teste");
    assert_eq!(status["contadores"]["1"]["qa1"], 1);
    assert_eq!(status["reservas_ativas"], json!([]));
    assert_eq!(fs::read_to_string(&journal).unwrap().lines().count(), 2);

    fs::remove_file(dir.join("estado.json")).unwrap();
    let corrupt = first.call("fluxo_estado", json!({}));
    assert_eq!(corrupt["isError"], true);
    assert!(
        content(&corrupt)["erro"]
            .as_str()
            .unwrap()
            .contains("Estado ausente")
    );
}

const VALID_BRIEF: &str = "## 1. Contexto
## 2. Objetivo e escopo
## 3. Requisitos e prioridades
## 4. Restrições e ambiente
Escrita permitida /repo
## 5. Autonomia e lacunas
## 6. Execução e validação
## 7. Critérios de conclusão
## 8. Entregáveis e evidências";

#[test]
fn invalid_brief_is_pending_and_does_not_spend_quota() {
    let flow = tempfile::tempdir().unwrap();
    let mut server = Server::new(flow.path());
    server.request(1, "initialize", json!({"protocolVersion":"2025-06-18"}));
    let cp = "BRIEF-CP-1.md";
    let qa = flow.path().join("BRIEF-QA1-1.md");
    fs::write(flow.path().join(cp), "CP").unwrap();
    fs::write(&qa, "QA").unwrap();
    let review = content(&server.call("revisores_exigidos", json!({"arquivo":cp})));
    assert_eq!(review["estado"], "PENDENTE");
    assert!(!review["erros"].as_array().unwrap().is_empty());
    assert_eq!(
        server.call("delegado_reservar", reservation("nova"))["isError"],
        true
    );
    let status = content(&server.call("fluxo_estado", json!({})));
    assert_eq!(status["reservas_ativas"], json!([]));
    assert_eq!(status["contadores"], json!({}));
    fs::write(&qa, VALID_BRIEF).unwrap();
    let accepted = server.call("delegado_reservar", reservation("nova"));
    assert_eq!(accepted["isError"], false, "{accepted}");
    fs::write(&qa, "alterado").unwrap();
    assert_eq!(
        server.call("delegado_reservar", reservation("nova")),
        accepted
    );
    let status = content(&server.call("fluxo_estado", json!({})));
    assert_eq!(status["contadores"]["1"]["qa1"], 1);
}

#[test]
fn required_reviewer_blocks_le_until_configured() {
    let flow = tempfile::tempdir().unwrap();
    let mut server = Server::new(flow.path());
    server.request(1, "initialize", json!({"protocolVersion":"2025-06-18"}));
    let cp = "BRIEF-CP-1.md";
    fs::write(
        flow.path().join(cp),
        VALID_BRIEF.replace("## 4.", "| Revisor | Exigido |\n| Segurança | sim |\n## 4."),
    )
    .unwrap();
    let args = json!({"papel":"LE","ciclo":"1","brief":cp,"correlacao":"a"});
    let denied = server.call("delegado_reservar", args.clone());
    assert!(
        content(&denied)["erro"]
            .as_str()
            .unwrap()
            .contains("REVISOR-SEGURANCA"),
        "{denied}"
    );
    fs::write(
        flow.path().join("papeis.toml"),
        "[REVISOR-SEGURANCA]\ncli='claude'\nmodelo='sonnet'",
    )
    .unwrap();
    assert_eq!(
        content(&server.call("revisores_exigidos", json!({"arquivo":cp})))["estado"],
        "ENTREGAR"
    );
    assert_eq!(server.call("delegado_reservar", args)["isError"], false);
}

#[test]
fn profile_distinguishes_catalog_from_account_access() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let flow = root.join("flow");
    fs::create_dir(&flow).unwrap();
    let cli = root.join("codex");
    fs::write(&cli,r#"#!/bin/sh
case "$1" in
app-server)
 read -r req
 echo '{"id":1,"result":{}}'
 read -r req
 read -r req
 echo '{"id":2,"result":{"data":[{"model":"alpha","supportedReasoningEfforts":[{"reasoningEffort":"medium"}]}]}}'
 ;;
exec)
 [ "$(/bin/cat)" = 'Responda apenas OK.' ] || exit 12
 echo called >> "$HOME/calls"
 if [ -f "$HOME/fail" ]; then echo sensitive >&2; exit 1; fi
 echo '{"type":"item.completed","item":{"type":"agent_message","text":"OK"}}'
 echo '{"type":"turn.completed"}'
 ;;
*) exit 10 ;;
esac
"#).unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o700)).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_orquestrador"));
    cmd.env_clear().env("HOME", root).env("PATH", root);
    let mut server = Server::start(&flow, cmd);
    server.request(1, "initialize", json!({"protocolVersion":"2025-06-18"}));
    let profile = flow.join("papeis.toml");
    let config =
        "[LE]\ncli='codex'\nmodelo='alpha'\nesforco='medium'\n[QA1]\ncli='codex'\nmodelo='alpha'";
    for invalid in [
        config.replace("alpha", "missing"),
        config.replace("medium", "high"),
    ] {
        fs::write(&profile, invalid).unwrap();
        let check = content(&server.call("perfil_validar", json!({"testar_acesso":"LE"})));
        assert_eq!(check["valido"], false);
        assert_eq!(check["modelos"]["LE"]["acesso"], "nao_testado");
    }
    fs::write(profile, config).unwrap();
    let local = content(&server.call("perfil_validar", json!({})));
    assert_eq!(
        local["modelos"]["LE"],
        json!({"catalogo_confirmado":true,"acesso":"nao_testado"})
    );
    assert!(!root.join("calls").exists());
    let live = content(&server.call("perfil_validar", json!({"testar_acesso":"LE"})));
    assert_eq!(live["modelos"]["LE"]["acesso"], "confirmado", "{live}");
    assert_eq!(live["modelos"]["QA1"]["acesso"], "nao_testado");
    fs::write(root.join("fail"), "").unwrap();
    let failed = content(&server.call("perfil_validar", json!({"testar_acesso":"QA1"})));
    assert_eq!(failed["valido"], false);
    assert_eq!(failed["modelos"]["QA1"]["acesso"], "falhou");
    assert!(!failed.to_string().contains("sensitive"));
    assert_eq!(
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

fn worker(root: &Path) -> Server {
    let flow = root.join("flow");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_orquestrador"));
    cmd.env_clear().env("HOME", root).env("PATH", root);
    let mut srv = Server::start(&flow, cmd);
    srv.request(1, "initialize", json!({"protocolVersion":"2025-06-18"}));
    srv
}

fn task_flow() -> tempfile::TempDir {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let flow = root.join("flow");
    fs::create_dir(&flow).unwrap();
    fs::write(flow.join("BRIEF-CP-1.md"), VALID_BRIEF).unwrap();
    fs::write(
        flow.join("papeis.toml"),
        "[LE]\ncli='codex'\nmodelo='alpha'\nesforco='medium'\n[limites]\norcamento_tokens=10\n",
    )
    .unwrap();
    let cli = root.join("codex");
    fs::write(&cli,r#"#!/bin/sh
case "$1" in
app-server)
 read -r req
 echo '{"id":1,"result":{}}'
 read -r req
 read -r req
 echo '{"id":2,"result":{"data":[{"model":"alpha","supportedReasoningEfforts":[{"reasoningEffort":"medium"}]}]}}'
 ;;
exec)
 case "$(/bin/cat)" in *"Escrita permitida /repo"*) ;; *) exit 12;; esac
 echo called >> "$HOME/calls"
 if [ -f "$HOME/slow" ]; then /bin/sleep 2; fi
 echo '{"type":"item.completed","item":{"type":"agent_message","text":"proposta"}}'
 echo '{"type":"turn.completed","usage":{"input_tokens":7,"output_tokens":3,"cost_usd":0.02}}'
 ;;
*) exit 10 ;;
esac
"#).unwrap();
    fs::set_permissions(cli, fs::Permissions::from_mode(0o700)).unwrap();
    temp
}
fn prepare(s: &mut Server) -> Value {
    let r=s.call("agente_preparar",json!({"papel":"LE","ciclo":"1","brief":"BRIEF-CP-1.md","correlacao":"teste","adaptativo":true}));
    assert_eq!(r["isError"], false, "{r}");
    json!({"confirmacao":content(&r)["confirmacao"],"autorizado_cp":true})
}
fn wait_finished(s: &mut Server) -> Value {
    for _ in 0..150 {
        let detail = content(&s.call("agente_consultar", json!({"correlacao":"teste"})));
        if detail["delegacao"]["liberada"] == true {
            return detail;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    panic!("Execução não finalizada.");
}
#[test]
fn mcp_approval_is_bound_to_brief_and_result_is_shared_without_rebilling() {
    let temp = task_flow();
    let root = temp.path();
    let mut a = worker(root);
    let mut b = worker(root);
    let mut grant = prepare(&mut a);
    grant["autorizado_cp"] = json!(false);
    assert_eq!(a.call("agente_executar", grant.clone())["isError"], true);
    grant["autorizado_cp"] = json!(true);
    fs::write(
        root.join("flow/BRIEF-CP-1.md"),
        format!("{VALID_BRIEF}\nalterado"),
    )
    .unwrap();
    assert_eq!(a.call("agente_executar", grant)["isError"], true);
    assert!(!root.join("calls").exists());
    let grant = prepare(&mut a);
    let job = a.call("agente_executar", grant.clone());
    assert_eq!(job["isError"], false, "{job}");
    let result = wait_finished(&mut b);
    assert_eq!(result["execucao"]["resultado"], "proposta", "{result}");
    assert_eq!(result["execucao"]["tokens_entrada"], 7);
    let report = content(&b.call("projeto_metricas", json!({})));
    assert_eq!(
        report["consumo"]["totais"]["tokens_entrada"]["valor"], 7,
        "{report}"
    );
    assert!(report["bloqueio_orcamento"].is_string());
    assert!(!report.to_string().contains("proposta"));
    assert_eq!(content(&b.call("agente_executar", grant)), result);
    let next = b.call(
        "agente_preparar",
        json!({"papel":"LE","ciclo":"1","brief":"BRIEF-CP-1.md","correlacao":"outra"}),
    );
    assert_eq!(next["isError"], true, "{next}");
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "called\n");
    assert_eq!(
        content(&a.call("fluxo_estado", json!({})))["reservas_ativas"],
        json!([])
    );
}
#[test]
fn mcp_cancellation_and_dead_owner_do_not_replay() {
    for kill in [false, true] {
        let temp = task_flow();
        let root = temp.path();
        fs::write(root.join("slow"), "1").unwrap();
        let mut a = worker(root);
        let mut b = worker(root);
        let grant = prepare(&mut a);
        let job = a.call("agente_executar", grant);
        assert_eq!(job["isError"], false, "{job}");
        for _ in 0..150 {
            if root.join("calls").exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(root.join("calls").exists());
        assert_eq!(
            b.call(
                "delegado_liberar",
                json!({"correlacao":"teste","motivo":"manual"})
            )["isError"],
            true
        );
        if kill {
            drop(a);
        } else {
            assert_eq!(
                b.call("agente_cancelar", json!({"correlacao":"teste"}))["isError"],
                false
            );
        }
        let result = wait_finished(&mut b);
        assert_eq!(
            result["execucao"]["estado"],
            if kill { "interrompida" } else { "cancelada" },
            "{result}"
        );
        assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "called\n");
        assert_eq!(
            content(&b.call("fluxo_estado", json!({})))["reservas_ativas"],
            json!([])
        );
    }
}

#[test]
fn evidence_is_bound_to_preview_and_quality_counts_the_entire_job() {
    let root = task_flow();
    let flow = root.path().join("flow");
    fs::write(
        flow.join("papeis.toml"),
        "[QA1]\ncli='codex'\nmodelo='alpha'\nesforco='medium'\n",
    )
    .unwrap();
    fs::write(flow.join("BRIEF-QA1-1.md"), VALID_BRIEF).unwrap();
    fs::create_dir(flow.join("capturas")).unwrap();
    let capture = flow.join("capturas/mobile.png");
    let image = |color: u8| {
        let mut enc = png::Encoder::new(fs::File::create(&capture).unwrap(), 1, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&[color, 12, 32])
            .unwrap();
    };
    image(0);
    let mut s = worker(root.path());
    let args = json!({"ciclo":"1","papel":"QA1","brief":"BRIEF-QA1-1.md","capturas":["mobile.png"],"correlacao":"teste"});
    let p = content(&s.call("agente_preparar", args.clone()));
    assert_eq!(p["autorizacao"]["capturas"][0]["largura"], 1, "{p}");
    image(1);
    let denied = s.call(
        "agente_executar",
        json!({"confirmacao":p["confirmacao"],"autorizado_cp":true}),
    );
    assert_eq!(denied["isError"], true);
    assert!(!root.path().join("calls").exists());
    let plan = content(&s.call("agente_preparar", args));
    let start = s.call(
        "agente_executar",
        json!({"confirmacao":plan["confirmacao"],"autorizado_cp":true}),
    );
    assert_eq!(start["isError"], false, "{start}");
    let result = wait_finished(&mut s);
    assert_eq!(
        plan["autorizacao"]["capturas"],
        result["delegacao"]["capturas"]
    );
    let entry = json!({"tarefa":"cartao","modo":"orquestrado","funcional":9,"estetica":7,"usabilidade":8,"minutos_usuario":null,
    "rodadas_agente":1,"intervencoes_usuario":0,"aceita":true,"tokens_externos":10,"tokens_retrabalho":5,
    "execucoes":[result["execucao"]["id"]],"observacoes":"QA móvel"});
    let measured = content(&s.call("qualidade_registrar", entry));
    assert_eq!(measured["tokens"], 20, "{measured}");
    assert_eq!(measured["qualidade"], 8.0);
    assert_eq!(
        content(&s.call("qualidade_listar", json!({})))["entregas"][0],
        measured
    );
}
