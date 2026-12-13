use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

struct Panel {
    child: Child,
    origin: String,
}

impl Panel {
    fn start(root: &Path) -> Self {
        for dir in ["flow", "home", "bin"] {
            fs::create_dir(root.join(dir)).unwrap();
        }
        let profile = root.join("papeis.toml");
        fs::write(&profile, "[LE]\ncli='agy'\nmodelo='alpha'\n").unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_orquestrador"))
            .arg("painel")
            .arg("--pasta")
            .arg(root.join("flow"))
            .arg("--perfil-padrao")
            .arg(profile)
            .env_clear()
            .env("HOME", root.join("home"))
            .env("PATH", root.join("bin"))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut origin = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut origin)
            .unwrap();
        Self {
            child,
            origin: origin.trim().into(),
        }
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        csrf: Option<&str>,
        body: Option<Value>,
    ) -> (u16, Value) {
        let host = self.origin.strip_prefix("http://").unwrap();
        let mut stream = TcpStream::connect(host).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut request = Vec::new();
        write!(
            request,
            "{method} {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {}\r\nConnection: close\r\n",
            self.origin
        )
        .unwrap();
        if let Some(csrf) = csrf {
            write!(request, "X-CSRF-Token: {csrf}\r\n").unwrap();
        }
        if let Some(body) = body {
            let body = body.to_string();
            write!(
                request,
                "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        } else {
            request.write_all(b"\r\n").unwrap();
        }
        stream.write_all(&request).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let (headers, body) = reply.split_once("\r\n\r\n").unwrap();
        (
            headers.split_whitespace().nth(1).unwrap().parse().unwrap(),
            serde_json::from_str(body).unwrap_or_else(|_| panic!("{reply}")),
        )
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn metrics_see_external_executions_and_count_only_reported_values() {
    let root = tempfile::tempdir().unwrap();
    let panel = Panel::start(root.path());
    let (status, empty) = panel.request("GET", "/api/metricas", None, None);
    assert_eq!(status, 200, "{empty}");
    assert_eq!(empty["grupos"], json!([]));
    assert_eq!(
        empty["totais"]["custo_usd"],
        json!({"valor":null,"sem_dado":0})
    );

    let conn = Connection::open(root.path().join("flow/.orquestrador/painel.sqlite3")).unwrap();
    let successful = "a".repeat(64);
    let sample = json!({
        "cli":"codex", "modelo":"alpha", "id":"fixture", "esforco":"high",
        "peso":1, "prioridade":1, "custo_relativo":91
    });
    for (id, status, role, duration, input, cached, output, cost) in [
        (
            'a',
            "concluida",
            "LE",
            Some(120),
            Some(50),
            Some(0),
            Some(6),
            Some(0.012),
        ),
        ('b', "concluida", "LE", None, Some(0), None, Some(4), None),
        ('c', "falhou", "LE", Some(80), None, None, None, None),
        ('d', "cancelada", "LE", None, None, None, None, None),
        ('e', "interrompida", "LE", None, None, None, None, None),
        ('f', "pendente", "LE", None, None, None, None, None),
        ('1', "executando", "LE", None, None, None, None, None),
        ('2', "cancelando", "LE", None, None, None, None, None),
        (
            '3',
            "concluida",
            "QA1",
            Some(40),
            Some(5),
            None,
            None,
            Some(0.0),
        ),
    ] {
        conn.execute(
            "INSERT INTO execucoes (
                id, confirmacao_hash, papel, candidato, estado, criada_em, duracao_ms,
                resultado, erro, tokens_entrada, tokens_entrada_cache, tokens_saida, custo_usd
             ) VALUES (?1, ?1, ?2, ?3, ?4, '2026-01-01T00:00:00Z', ?5,
                'RESULTADO PRIVADO', 'ERRO PRIVADO', ?6, ?7, ?8, ?9)",
            params![
                id.to_string().repeat(64),
                role,
                sample.to_string(),
                status,
                duration,
                input,
                cached,
                output,
                cost,
            ],
        )
        .unwrap();
    }
    let (status, report) = panel.request("GET", "/api/metricas", None, None);
    assert_eq!(status, 200, "{report}");
    let totals = &report["totais"];
    assert_eq!(totals["execucoes"], 9);
    assert_eq!(totals["sucessos"], 3);
    assert_eq!(totals["falhas"], 1);
    assert_eq!(totals["ativas"], 3);
    assert_eq!(totals["canceladas"], 1);
    assert_eq!(totals["interrompidas"], 1);
    assert_eq!(totals["tempo_medio_ms"], json!({"valor":80.0,"sem_dado":6}));
    assert_eq!(totals["tokens_entrada"], json!({"valor":55,"sem_dado":6}));
    assert_eq!(totals["tokens_saida"], json!({"valor":10,"sem_dado":7}));
    assert_eq!(
        totals["tokens_entrada_cache"],
        json!({"valor":0,"sem_dado":8})
    );
    assert_eq!(totals["custo_usd"], json!({"valor":0.012,"sem_dado":7}));
    let groups = report["grupos"].as_array().unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["cli"], "codex");
    assert_eq!(groups[0]["modelo"], "alpha");
    assert_eq!(groups[0]["papel"], "LE");
    assert_eq!(groups[1]["papel"], "QA1");
    assert_eq!(
        groups[1]["tokens_entrada_cache"],
        json!({"valor":null,"sem_dado":1})
    );
    assert_eq!(groups[1]["custo_usd"], json!({"valor":0.0,"sem_dado":0}));
    let report = report.to_string();
    for private in ["PRIVADO", "custo_relativo", successful.as_str()] {
        assert!(!report.contains(private));
    }

    let (status, bootstrap) = panel.request("GET", "/api/painel", None, None);
    assert_eq!(status, 200, "{bootstrap}");
    let csrf = bootstrap["csrf"].as_str();
    let decision = |id: &str, csrf, approved| {
        panel.request(
            "POST",
            &format!("/api/execucoes/{id}/avaliar"),
            csrf,
            Some(json!({"aprovada": approved})),
        )
    };
    assert_eq!(decision(&successful, None, true).0, 403);
    assert_eq!(decision(&"f".repeat(64), csrf, true).0, 409);
    assert_eq!(decision(&"c".repeat(64), csrf, true).0, 409);
    assert_eq!(decision(&"4".repeat(64), csrf, true).0, 404);
    for approved in [true, false] {
        let (status, saved) = decision(&successful, csrf, approved);
        assert_eq!(status, 200, "{saved}");
        assert_eq!(saved, json!({"execucao_id":successful,"aprovada":approved}));
        let (_, detail) = panel.request("GET", &format!("/api/execucoes/{successful}"), None, None);
        assert_eq!(detail["avaliacao"], approved);
    }
    let (_, report) = panel.request("GET", "/api/metricas", None, None);
    assert_eq!(
        report["totais"]["avaliacoes"],
        json!({"aprovadas":0,"reprovadas":1,"sem_avaliacao":2})
    );
    assert_eq!(
        conn.query_row("SELECT count(*) FROM avaliacoes", [], |row| row
            .get::<_, u64>(0))
            .unwrap(),
        1
    );
}
