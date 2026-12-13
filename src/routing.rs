use crate::ToolResult;
use crate::panel_profile::Candidate;
use rusqlite::Connection;
use serde::Deserialize;
use serde_json::{Value, json};

const MIN_AMOSTRAS: u64 = 2;
const ERRO_HISTORICO: &str = "Não foi possível consultar o histórico de roteamento.";
const ERRO_ORCAMENTO: &str = "Não foi possível verificar o orçamento do projeto.";

#[derive(Deserialize)]
struct Identidade {
    id: String,
    cli: String,
    modelo: String,
    esforco: String,
}

#[derive(Default)]
struct Media {
    amostras: u64,
    valor: f64,
}

impl Media {
    fn registrar(&mut self, valor: f64) {
        self.amostras += 1;
        self.valor += (valor - self.valor) / self.amostras as f64;
    }

    fn observada(&self) -> Option<f64> {
        (self.amostras > 0).then_some(self.valor)
    }

    fn comparavel(&self, concluidas: u64) -> bool {
        self.amostras >= MIN_AMOSTRAS && self.amostras == concluidas
    }
}

#[derive(Default)]
struct Historico {
    concluidas: u64,
    falhas: u64,
    aprovadas: u64,
    rejeitadas: u64,
    custo: Media,
    duracao: Media,
}

impl Historico {
    fn qualidade(&self) -> Option<f64> {
        taxa_ajustada(self.aprovadas, self.rejeitadas)
    }

    fn confiabilidade(&self) -> Option<f64> {
        taxa_ajustada(self.concluidas, self.falhas)
    }
}

fn taxa_ajustada(sucessos: u64, falhas: u64) -> Option<f64> {
    let amostras = sucessos + falhas;
    // Suaviza com duas observações virtuais de cada resultado.
    (amostras >= MIN_AMOSTRAS).then(|| (sucessos as f64 + 2.0) / (amostras as f64 + 4.0))
}

fn consultar_historico(
    conn: &Connection,
    role: &str,
    candidates: &[Candidate],
) -> rusqlite::Result<Vec<Historico>> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS avaliacoes (
            execucao_id TEXT PRIMARY KEY,
            aprovada INTEGER NOT NULL CHECK(aprovada IN (0, 1))
        )",
    )?;
    let mut stmt = conn.prepare(
        "SELECT e.candidato, e.estado, a.aprovada, e.custo_usd, e.duracao_ms
         FROM execucoes e LEFT JOIN avaliacoes a ON a.execucao_id = e.id
         WHERE e.papel = ?1 AND e.estado IN ('concluida', 'falhou')
         ORDER BY e.rowid",
    )?;
    let mut rows = stmt.query([role])?;
    let mut historicos: Vec<_> = candidates.iter().map(|_| Historico::default()).collect();
    while let Some(row) = rows.next()? {
        let candidato: String = row.get(0)?;
        let Ok(identidade) = serde_json::from_str::<Identidade>(&candidato) else {
            continue;
        };
        let Some(indice) = candidates.iter().position(|c| {
            c.id == identidade.id
                && c.cli == identidade.cli
                && c.modelo == identidade.modelo
                && c.esforco == identidade.esforco
        }) else {
            continue;
        };
        let historico = &mut historicos[indice];
        if row.get::<_, String>(1)? == "falhou" {
            historico.falhas += 1;
            continue;
        }

        historico.concluidas += 1;
        match row.get::<_, Option<bool>>(2)? {
            Some(true) => historico.aprovadas += 1,
            Some(false) => historico.rejeitadas += 1,
            None => {}
        }
        if let Some(custo) = row
            .get::<_, Option<f64>>(3)?
            .filter(|v| v.is_finite() && *v >= 0.0)
        {
            historico.custo.registrar(custo);
        }
        if let Some(duracao) = row.get::<_, Option<u64>>(4)? {
            historico.duracao.registrar(duracao as f64);
        }
    }
    Ok(historicos)
}

fn manter_melhores(opcoes: &mut Vec<usize>, pontuar: impl Fn(usize) -> f64) -> bool {
    let antes = opcoes.len();
    let melhor = opcoes
        .iter()
        .map(|&i| pontuar(i))
        .fold(f64::NEG_INFINITY, f64::max);
    opcoes.retain(|&i| {
        let pontuacao = pontuar(i);
        let tolerancia = pontuacao.abs().max(melhor.abs()) * (4.0 * f64::EPSILON);
        (pontuacao - melhor).abs() <= tolerancia
    });
    opcoes.len() < antes
}

pub(crate) fn recommend(conn: &Connection, role: &str, candidates: &[Candidate]) -> ToolResult {
    if candidates.is_empty() {
        return Err(format!("Nenhum candidato elegível para {role}."));
    }
    let historicos = consultar_historico(conn, role, candidates).map_err(|_| ERRO_HISTORICO)?;
    let mut opcoes: Vec<_> = (0..candidates.len()).collect();
    let mut motivos = Vec::new();

    if manter_melhores(&mut opcoes, |i| historicos[i].qualidade().unwrap_or(0.5)) {
        motivos.push("maior taxa ajustada de aprovação humana");
    }
    if manter_melhores(&mut opcoes, |i| {
        historicos[i].confiabilidade().unwrap_or(0.5)
    }) {
        motivos.push("maior taxa ajustada de conclusão");
    }
    if opcoes
        .iter()
        .all(|&i| historicos[i].custo.comparavel(historicos[i].concluidas))
    {
        if manter_melhores(&mut opcoes, |i| -historicos[i].custo.valor) {
            motivos.push("menor custo real médio em USD por conclusão");
        }
    } else if opcoes
        .iter()
        .any(|&i| historicos[i].confiabilidade().is_some())
        && opcoes.iter().all(|&i| {
            candidates[i]
                .custo_relativo
                .is_some_and(|v| v.is_finite() && v >= 0.0)
        })
        && manter_melhores(&mut opcoes, |i| {
            -candidates[i].custo_relativo.unwrap_or_default()
        })
    {
        motivos.push("menor custo relativo informado");
    }
    if opcoes
        .iter()
        .all(|&i| historicos[i].duracao.comparavel(historicos[i].concluidas))
        && manter_melhores(&mut opcoes, |i| -historicos[i].duracao.valor)
    {
        motivos.push("menor duração média por conclusão");
    }
    if manter_melhores(&mut opcoes, |i| -f64::from(candidates[i].prioridade)) {
        motivos.push("maior prioridade configurada");
    }
    if opcoes.len() > 1 {
        motivos.push("ordem dos candidatos na lista");
    }
    let motivo = if motivos.is_empty() {
        "Único candidato elegível.".to_owned()
    } else {
        format!("Recomendação por {}.", motivos.join(", depois por "))
    };
    let comparacao: Vec<_> = candidates
        .iter()
        .zip(&historicos)
        .map(|(c, h)| {
            json!({
                "id": c.id,
                "prioridade": c.prioridade,
                "concluidas": h.concluidas,
                "falhas": h.falhas,
                "aprovadas": h.aprovadas,
                "rejeitadas": h.rejeitadas,
                "taxa_aprovacao_ajustada": h.qualidade(),
                "taxa_conclusao_ajustada": h.confiabilidade(),
                "custo_medio_usd": h.custo.observada(),
                "amostras_custo": h.custo.amostras,
                "custo_relativo": c.custo_relativo,
                "duracao_media_ms": h.duracao.observada(),
                "amostras_duracao": h.duracao.amostras,
            })
        })
        .collect();
    Ok(json!({"candidato": candidates[opcoes[0]], "motivo": motivo, "comparacao": comparacao}))
}

fn limite(limits: &Value, chave: &str) -> Result<u64, String> {
    match limits.get(chave) {
        None => Ok(0),
        Some(valor) => valor
            .as_u64()
            .ok_or_else(|| format!("Informe {chave} como inteiro não negativo.")),
    }
}

/// Use a mesma transação IMMEDIATE para a checagem e o registro da chamada pendente.
pub(crate) fn check_budget(conn: &Connection, limits: &Value) -> Result<(), String> {
    if !limits.is_null() && !limits.is_object() {
        return Err("Os limites de orçamento devem formar um objeto.".into());
    }
    let centavos = limite(limits, "orcamento_centavos_usd")?;
    let tokens = limite(limits, "orcamento_tokens")?;
    if centavos == 0 && tokens == 0 {
        return Ok(());
    }

    verificar_consumo(conn, centavos, tokens).map_err(|_| ERRO_ORCAMENTO.to_owned())?
}

fn verificar_consumo(
    conn: &Connection,
    centavos: u64,
    tokens: u64,
) -> rusqlite::Result<Result<(), String>> {
    let mut stmt = conn.prepare(
        "SELECT estado, custo_usd, tokens_entrada, tokens_saida FROM execucoes ORDER BY rowid",
    )?;
    let mut rows = stmt.query([])?;
    let teto_usd = centavos as f64 / 100.0;
    let mut custo_total = 0.0_f64;
    let mut compensacao = 0.0;
    let mut tokens_total = 0_u64;
    let mut falta_custo = false;
    let mut faltam_tokens = false;
    while let Some(row) = rows.next()? {
        let estado: String = row.get(0)?;
        if matches!(estado.as_str(), "pendente" | "executando" | "cancelando") {
            return Ok(Err(
                "Aguarde a execução ativa para iniciar outra com orçamento configurado.".into(),
            ));
        }
        let concluida = estado == "concluida";
        if centavos > 0 {
            match row
                .get::<_, f64>(1)
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
            {
                Some(custo) if custo_total < teto_usd => {
                    // Soma compensada em USD, preservando frações de centavo.
                    let parcela = custo.min(teto_usd) - compensacao;
                    let soma = custo_total + parcela;
                    compensacao = (soma - custo_total) - parcela;
                    custo_total = soma;
                }
                Some(_) => {}
                None => falta_custo |= concluida,
            }
        }
        if tokens > 0 {
            // Orçamento em termos dos totais registrados de entrada e saída.
            let entrada = row.get::<_, u64>(2).ok();
            let saida = row.get::<_, u64>(3).ok();
            faltam_tokens |= concluida && (entrada.is_none() || saida.is_none());
            tokens_total = tokens_total
                .saturating_add(entrada.unwrap_or_default())
                .saturating_add(saida.unwrap_or_default());
        }
    }
    let recusa = if centavos > 0 && custo_total.next_up() >= teto_usd {
        Some(format!(
            "Orçamento do projeto de {centavos} centavos de USD atingido."
        ))
    } else if tokens > 0 && tokens_total >= tokens {
        Some(format!("Orçamento do projeto de {tokens} tokens atingido."))
    } else if falta_custo {
        Some("Há execuções concluídas sem custo em USD válido para verificar o orçamento.".into())
    } else if faltam_tokens {
        Some("Há execuções concluídas sem tokens de entrada ou saída válidos para verificar o orçamento.".into())
    } else {
        None
    };
    Ok(recusa.map_or(Ok(()), Err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::params;

    fn banco() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE execucoes (
                id TEXT NOT NULL UNIQUE,
                papel TEXT NOT NULL,
                candidato TEXT NOT NULL,
                estado TEXT NOT NULL,
                duracao_ms INTEGER,
                resultado TEXT,
                tokens_entrada INTEGER,
                tokens_entrada_cache INTEGER,
                tokens_saida INTEGER,
                custo_usd REAL
            )",
        )
        .unwrap();
        conn
    }

    fn candidato(id: &str, prioridade: u32) -> Candidate {
        Candidate {
            id: id.into(),
            cli: "codex".into(),
            modelo: "modelo".into(),
            esforco: "medium".into(),
            peso: 50.0,
            prioridade,
            custo_relativo: Some(1.0),
        }
    }

    fn inserir(conn: &Connection, role: &str, c: &Candidate, estado: &str) -> i64 {
        conn.execute(
            "INSERT INTO execucoes (id, papel, candidato, estado, resultado)
             VALUES (lower(hex(randomblob(16))), ?1, ?2, ?3, 'texto que deve ficar fora do roteamento')",
            params![role, serde_json::to_string(c).unwrap(), estado],
        ).unwrap();
        conn.last_insert_rowid()
    }

    fn avaliar(conn: &Connection, rowid: i64, aprovada: bool) {
        conn.execute(
            "INSERT INTO avaliacoes SELECT id, ?2 FROM execucoes WHERE rowid = ?1",
            params![rowid, aprovada],
        )
        .unwrap();
    }

    #[test]
    fn sem_historico_respeita_prioridade_e_ordem_e_uma_amostra_nao_decide() {
        let conn = banco();
        let mut candidates = [candidato("a", 2), candidato("b", 1), candidato("c", 1)];
        candidates[2].custo_relativo = Some(0.0);
        assert!(
            recommend(&conn, "LE", &[])
                .unwrap_err()
                .contains("Nenhum candidato")
        );
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(
            escolha["candidato"],
            serde_json::to_value(&candidates[1]).unwrap()
        );
        avaliar(
            &conn,
            inserir(&conn, "LE", &candidates[0], "concluida"),
            true,
        );
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(escolha["candidato"]["id"], "b");
        assert_eq!(escolha["comparacao"][0]["aprovadas"], 1);
        assert!(escolha["comparacao"][0]["taxa_aprovacao_ajustada"].is_null());
    }

    #[test]
    fn qualidade_e_confiabilidade_usam_apenas_o_historico_correspondente() {
        let conn = banco();
        let candidates = [candidato("a", 2), candidato("b", 1)];
        recommend(&conn, "LE", &candidates).unwrap();
        let [a, b] = &candidates;
        for _ in 0..2 {
            avaliar(&conn, inserir(&conn, "LE", a, "concluida"), true);
            avaliar(&conn, inserir(&conn, "LE", b, "concluida"), false);
            inserir(&conn, "LE", a, "falhou");
        }

        let outro_id = candidato("outro", 2);
        let outro_cli = Candidate {
            cli: "claude".into(),
            ..a.clone()
        };
        let outro_modelo = Candidate {
            modelo: "outro".into(),
            ..a.clone()
        };
        let outro_esforco = Candidate {
            esforco: "high".into(),
            ..a.clone()
        };
        for (papel, candidato) in [
            ("QA1", a),
            ("LE", &outro_id),
            ("LE", &outro_cli),
            ("LE", &outro_modelo),
            ("LE", &outro_esforco),
        ] {
            avaliar(&conn, inserir(&conn, papel, candidato, "concluida"), false);
        }
        avaliar(&conn, inserir(&conn, "LE", a, "cancelada"), false);
        inserir(&conn, "LE", a, "interrompida");
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(escolha["candidato"]["id"], "a");
        assert!(
            escolha["motivo"]
                .as_str()
                .unwrap()
                .contains("aprovação humana")
        );
        assert_eq!(escolha["comparacao"][0]["concluidas"], 2);
        assert_eq!(escolha["comparacao"][0]["rejeitadas"], 0);
        assert_eq!(escolha["comparacao"][0]["falhas"], 2);
        assert!(!escolha.to_string().contains("texto que deve ficar fora"));

        conn.execute("DELETE FROM avaliacoes", []).unwrap();
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(escolha["candidato"]["id"], "b");
        assert!(
            escolha["motivo"]
                .as_str()
                .unwrap()
                .contains("taxa ajustada de conclusão")
        );
    }

    #[test]
    fn custo_real_completo_precede_custo_relativo_e_duracao() {
        let conn = banco();
        let mut candidates = [candidato("a", 2), candidato("b", 1)];
        candidates[1].custo_relativo = Some(0.5);
        for (c, custo, duracao) in [(&candidates[0], 0.01, 50), (&candidates[1], 0.03, 200)] {
            for _ in 0..2 {
                let id = inserir(&conn, "LE", c, "concluida");
                conn.execute(
                    "UPDATE execucoes SET custo_usd=?2, duracao_ms=?3 WHERE rowid=?1",
                    params![id, custo, duracao],
                )
                .unwrap();
            }
        }
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(escolha["candidato"]["id"], "a");
        assert!(escolha["motivo"].as_str().unwrap().contains("custo real"));

        conn.execute("UPDATE execucoes SET custo_usd=NULL WHERE rowid=1", [])
            .unwrap();
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(escolha["candidato"]["id"], "b");
        assert!(
            escolha["motivo"]
                .as_str()
                .unwrap()
                .contains("custo relativo")
        );

        candidates[1].custo_relativo = None;
        let escolha = recommend(&conn, "LE", &candidates).unwrap();
        assert_eq!(escolha["candidato"]["id"], "a");
        assert!(
            escolha["motivo"]
                .as_str()
                .unwrap()
                .contains("duração média")
        );
    }

    #[test]
    fn orcamento_acumula_o_projeto_e_recusa_ao_atingir_qualquer_teto() {
        let conn = banco();
        let c = candidato("a", 1);
        inserir(&conn, "LE", &c, "concluida");
        inserir(&conn, "QA1", &c, "cancelada");
        conn.execute(
            "UPDATE execucoes SET custo_usd=0.005, tokens_entrada=3,
                tokens_entrada_cache=2, tokens_saida=2",
            [],
        )
        .unwrap();
        assert!(
            check_budget(
                &conn,
                &json!({"orcamento_centavos_usd": 2, "orcamento_tokens": 11})
            )
            .is_ok()
        );
        assert!(
            check_budget(
                &conn,
                &json!({"orcamento_centavos_usd": 1, "orcamento_tokens": 11})
            )
            .unwrap_err()
            .contains("centavos de USD atingido")
        );
        assert!(
            check_budget(
                &conn,
                &json!({"orcamento_centavos_usd": 2, "orcamento_tokens": 10})
            )
            .unwrap_err()
            .contains("tokens atingido")
        );
    }

    #[test]
    fn orcamento_exige_somente_as_metricas_dos_limites_ativos() {
        let conn = banco();
        let c = candidato("a", 1);
        inserir(&conn, "LE", &c, "concluida");
        inserir(&conn, "LE", &c, "falhou");
        let usd = json!({"orcamento_centavos_usd": 1});
        let tokens = json!({"orcamento_tokens": 2});
        assert!(check_budget(&conn, &usd).unwrap_err().contains("sem custo"));
        assert!(
            check_budget(&conn, &tokens)
                .unwrap_err()
                .contains("sem tokens")
        );
        conn.execute(
            "UPDATE execucoes SET custo_usd=0, tokens_entrada=0 WHERE estado='concluida'",
            [],
        )
        .unwrap();
        assert!(check_budget(&conn, &usd).is_ok());
        assert!(
            check_budget(&conn, &tokens)
                .unwrap_err()
                .contains("sem tokens")
        );
        conn.execute(
            "UPDATE execucoes SET tokens_saida=0 WHERE estado='concluida'",
            [],
        )
        .unwrap();
        assert!(check_budget(&conn, &tokens).is_ok());
    }

    #[test]
    fn somente_limite_ativo_impede_chamadas_simultaneas() {
        let conn = banco();
        let c = candidato("a", 1);
        for estado in ["pendente", "executando", "cancelando"] {
            let rowid = inserir(&conn, "QA2", &c, estado);
            assert!(
                check_budget(&conn, &json!({"orcamento_tokens": 1}))
                    .unwrap_err()
                    .contains("execução ativa")
            );
            assert!(
                check_budget(&conn, &json!({"orcamento_centavos_usd": 1}))
                    .unwrap_err()
                    .contains("execução ativa")
            );
            assert!(check_budget(&conn, &json!({"orcamento_centavos_usd": 0})).is_ok());
            conn.execute("DELETE FROM execucoes WHERE rowid=?1", [rowid])
                .unwrap();
        }
        assert!(check_budget(&conn, &json!({})).is_ok());
        for invalido in [json!(-1), json!(1.5), json!("1"), Value::Null] {
            assert!(
                check_budget(&conn, &json!({"orcamento_tokens": invalido}))
                    .unwrap_err()
                    .contains("inteiro não negativo")
            );
        }
    }
}
