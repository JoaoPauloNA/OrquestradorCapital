use crate::{Context, executions, panel_files};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, json};
use std::collections::HashSet;

fn db<T>(result: rusqlite::Result<T>) -> Result<T, String> {
    result.map_err(|_| panel_files::DATABASE_ERROR.into())
}

fn initialize(conn: &Connection) -> Result<(), String> {
    db(conn.execute_batch(
        "PRAGMA foreign_keys=ON;
         CREATE TABLE IF NOT EXISTS qualidade_entregas (
             id INTEGER PRIMARY KEY,
             tarefa TEXT NOT NULL,
             modo TEXT NOT NULL,
             dados TEXT NOT NULL,
             UNIQUE(tarefa, modo)
         );
         CREATE TABLE IF NOT EXISTS qualidade_execucoes (
             execucao_id TEXT NOT NULL PRIMARY KEY,
             entrega_id INTEGER NOT NULL REFERENCES qualidade_entregas(id) ON DELETE CASCADE
         );
         CREATE INDEX IF NOT EXISTS qualidade_execucoes_entrega
             ON qualidade_execucoes(entrega_id);",
    ))
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Modo {
    Direto,
    Orquestrado,
}

impl Modo {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Direto => "direto",
            Self::Orquestrado => "orquestrado",
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entrega {
    tarefa: String,
    modo: Modo,
    funcional: u8,
    estetica: Option<Number>,
    usabilidade: Option<Number>,
    aceita: bool,
    minutos_usuario: Option<u64>,
    rodadas_agente: u64,
    intervencoes_usuario: u64,
    tokens_externos: Option<u64>,
    execucoes: Vec<String>,
    observacoes: String,
    tokens_retrabalho: Option<u64>,
}

impl Entrega {
    fn notas(&self) -> impl Iterator<Item = f64> {
        [self.estetica.as_ref(), self.usabilidade.as_ref()]
            .into_iter()
            .flatten()
            .filter_map(Number::as_f64)
            .chain([f64::from(self.funcional)])
    }

    fn validate(&self) -> Result<(), String> {
        if self.tarefa.trim().is_empty() {
            return Err("Informe o identificador ou nome da tarefa.".into());
        }
        if self.notas().any(|nota| !(0.0..=10.0).contains(&nota)) {
            return Err("As notas da entrega devem estar entre 0 e 10.".into());
        }
        if self.observacoes.chars().count() > 2000 {
            return Err("As observações devem ter até 2000 caracteres.".into());
        }
        let mut ids = HashSet::new();
        for id in &self.execucoes {
            if !executions::valid_id(id) {
                return Err("Identificador de execução inválido.".into());
            }
            if !ids.insert(id) {
                return Err("Há identificadores de execução duplicados na entrega.".into());
            }
        }
        Ok(())
    }

    fn response(&self, tokens: Option<u64>) -> Result<Value, String> {
        let qualidade = self.notas().sum::<f64>() / self.notas().count() as f64;
        let pontos_por_mil = tokens
            .filter(|&total| self.aceita && total > 0)
            .map(|total| qualidade * 1000.0 / total as f64);
        let mut response = serde_json::to_value(self).map_err(|_| panel_files::DATABASE_ERROR)?;
        response["qualidade"] = json!(qualidade);
        response["tokens"] = json!(tokens);
        response["pontos_por_mil"] = json!(pontos_por_mil);
        // Uma execução pode receber métricas depois de a entrega ser registrada.
        if let (Some(retrabalho), Some(total)) = (self.tokens_retrabalho, tokens)
            && retrabalho > total
        {
            response["tokens_retrabalho"] = Value::Null;
        }
        Ok(response)
    }
}

struct Consumo {
    tokens: Option<u64>,
    todas_execucoes_existem: bool,
}

fn consumo(conn: &Connection, entrega: &Entrega) -> Result<Consumo, String> {
    let mut consulta =
        db(conn.prepare_cached("SELECT tokens_entrada, tokens_saida FROM execucoes WHERE id=?1"))?;
    let mut soma = entrega.tokens_externos.map(u128::from);
    let mut todas_execucoes_existem = true;
    for id in &entrega.execucoes {
        let medicao = db(consulta
            .query_row([id], |row| {
                Ok((row.get::<_, u64>(0).ok(), row.get::<_, u64>(1).ok()))
            })
            .optional())?;
        todas_execucoes_existem &= medicao.is_some();
        let parcelas = medicao.and_then(|(entrada, saida)| entrada.zip(saida));
        // tokens_entrada já inclui a parcela de cache quando informada.
        soma = soma
            .zip(parcelas)
            .map(|(soma, (entrada, saida))| soma + u128::from(entrada) + u128::from(saida));
    }
    let tokens = soma
        .map(u64::try_from)
        .transpose()
        .map_err(|_| "O total de tokens excede o intervalo de inteiros suportado.")?;
    Ok(Consumo {
        tokens,
        todas_execucoes_existem,
    })
}

/// Para comparar os modos, use a mesma tarefa e as mesmas dimensões avaliadas.
pub(crate) fn list(ctx: &Context) -> Result<Value, String> {
    let mut conn = panel_files::store(ctx)?;
    initialize(&conn)?;
    let tx = db(conn.transaction())?;
    let mut stmt = db(tx.prepare("SELECT dados FROM qualidade_entregas ORDER BY id DESC"))?;
    let mut rows = db(stmt.query([]))?;
    let mut entregas = Vec::new();
    while let Some(row) = db(rows.next())? {
        let dados: String = db(row.get(0))?;
        let entrega: Entrega =
            serde_json::from_str(&dados).map_err(|_| panel_files::DATABASE_ERROR)?;
        entregas.push(entrega.response(consumo(&tx, &entrega)?.tokens)?);
    }
    Ok(json!({"entregas": entregas}))
}

pub(crate) fn save(ctx: &Context, input: Value) -> Result<Value, String> {
    let entrega: Entrega =
        serde_json::from_value(input).map_err(|_| "Campos da entrega inválidos ou ausentes.")?;
    entrega.validate()?;
    let mut conn = panel_files::store(ctx)?;
    initialize(&conn)?;
    let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let Consumo {
        tokens,
        todas_execucoes_existem,
    } = consumo(&tx, &entrega)?;
    if !todas_execucoes_existem {
        return Err("Há execuções que não existem no histórico.".into());
    }
    if let (Some(retrabalho), Some(total)) = (entrega.tokens_retrabalho, tokens)
        && retrabalho > total
    {
        return Err("Os tokens de retrabalho excedem o total da entrega.".into());
    }
    let dados = serde_json::to_string(&entrega).map_err(|_| panel_files::DATABASE_ERROR)?;
    let chave = params![entrega.tarefa, entrega.modo.as_str()];
    // Reinserir dá à substituição a posição mais recente e libera os vínculos antigos.
    db(tx.execute(
        "DELETE FROM qualidade_entregas WHERE tarefa=?1 AND modo=?2",
        chave,
    ))?;
    db(tx.execute(
        "INSERT INTO qualidade_entregas(tarefa, modo, dados) VALUES (?1, ?2, ?3)",
        params![entrega.tarefa, entrega.modo.as_str(), dados],
    ))?;
    let entrega_id = tx.last_insert_rowid();
    {
        let mut vincular = db(tx.prepare(
            "INSERT INTO qualidade_execucoes(execucao_id, entrega_id) VALUES (?1, ?2)
             ON CONFLICT(execucao_id) DO NOTHING",
        ))?;
        for id in &entrega.execucoes {
            if db(vincular.execute(params![id, entrega_id]))? == 0 {
                return Err("Uma execução já está vinculada a outra entrega.".into());
            }
        }
    }
    let response = entrega.response(tokens)?;
    db(tx.commit())?;
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn banco() -> (tempfile::TempDir, Context, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let pasta = dir.path().canonicalize().unwrap();
        std::fs::create_dir(pasta.join(".orquestrador")).unwrap();
        let ctx = Context {
            raiz_repositorios: pasta.clone(),
            pasta,
            modelos: None,
            perfil_padrao: None,
        };
        let conn = executions::Executions::database(&ctx).unwrap();
        (dir, ctx, conn)
    }

    fn execucao(
        conn: &Connection,
        n: u8,
        estado: &str,
        entrada: Option<u64>,
        saida: Option<u64>,
    ) -> String {
        let id = format!("{n:064x}");
        conn.execute(
            "INSERT INTO execucoes (
                id, confirmacao_hash, papel, candidato, estado, criada_em,
                resultado, erro, tokens_entrada, tokens_saida, tokens_entrada_cache, custo_usd
             ) VALUES (?1, ?1, 'LE', 'candidato privado', ?2, 'agora',
                'resultado privado', 'erro privado', ?3, ?4, 10, 4.50)",
            params![id, estado, entrada, saida],
        )
        .unwrap();
        id
    }

    fn entrega(tarefa: &str, modo: &str, ids: &[String]) -> Value {
        json!({
            "tarefa": tarefa,
            "modo": modo,
            "funcional": 8,
            "estetica": null,
            "usabilidade": 6,
            "aceita": true,
            "minutos_usuario": 4,
            "rodadas_agente": 2,
            "intervencoes_usuario": 1,
            "tokens_externos": 50,
            "execucoes": ids,
            "observacoes": "Evidência e orientações de QA."
        })
    }

    #[test]
    fn agrega_entrega_e_expoe_apenas_os_campos_do_contrato() {
        let (_dir, ctx, conn) = banco();
        assert_eq!(list(&ctx).unwrap(), json!({"entregas": []}));
        let a = execucao(&conn, 1, "concluida", Some(60), Some(40));
        let b = execucao(&conn, 2, "cancelada", Some(30), Some(20));
        let mut esperado = entrega("ajuste", "orquestrado", &[b, a]);
        esperado["tokens_retrabalho"] = json!(30);
        let salvo = save(&ctx, esperado.clone()).unwrap();
        esperado["qualidade"] = json!(7.0);
        esperado["tokens"] = json!(200);
        esperado["pontos_por_mil"] = json!(35.0);
        assert_eq!(salvo, esperado);
        assert_eq!(list(&ctx).unwrap(), json!({"entregas": [esperado]}));
    }

    #[test]
    fn preserva_desconhecidos_e_recalcula_com_o_historico() {
        let (_dir, ctx, conn) = banco();
        let a = execucao(&conn, 1, "falhou", None, Some(5));
        let b = execucao(&conn, 2, "cancelada", Some(7), None);
        let mut dados = entrega("ajuste", "direto", &[a.clone(), b.clone()]);
        for campo in [
            "estetica",
            "usabilidade",
            "minutos_usuario",
            "tokens_externos",
        ] {
            dados.as_object_mut().unwrap().remove(campo);
        }
        let salvo = save(&ctx, dados.clone()).unwrap();
        for campo in [
            "estetica",
            "usabilidade",
            "minutos_usuario",
            "tokens_externos",
            "tokens_retrabalho",
            "tokens",
            "pontos_por_mil",
        ] {
            assert_eq!(salvo.get(campo), Some(&Value::Null));
        }
        assert_eq!(salvo["qualidade"], 8.0);

        dados["tokens_externos"] = json!(0);
        dados["tokens_retrabalho"] = json!(13);
        let salvo = save(&ctx, dados.clone()).unwrap();
        assert_eq!(salvo["tokens"], Value::Null);
        assert_eq!(salvo["tokens_retrabalho"], 13);
        conn.execute("UPDATE execucoes SET tokens_entrada=0 WHERE id=?1", [&a])
            .unwrap();
        assert_eq!(list(&ctx).unwrap()["entregas"][0]["tokens"], Value::Null);
        conn.execute("UPDATE execucoes SET tokens_saida=0 WHERE id=?1", [&b])
            .unwrap();
        let lista = list(&ctx).unwrap();
        assert_eq!(lista["entregas"][0]["tokens"], 12);
        assert!(lista["entregas"][0]["tokens_retrabalho"].is_null());
        dados["tokens_retrabalho"] = json!(3);
        assert_eq!(save(&ctx, dados).unwrap()["tokens_retrabalho"], 3);
    }

    #[test]
    fn substitui_par_e_atualiza_ordem_com_vinculos_atomicos() {
        let (_dir, ctx, conn) = banco();
        let a = execucao(&conn, 1, "concluida", Some(60), Some(40));
        let b = execucao(&conn, 2, "concluida", Some(60), Some(40));
        let c = execucao(&conn, 3, "concluida", Some(60), Some(40));
        let direto = entrega("ajuste", "direto", std::slice::from_ref(&a));
        let orquestrado = entrega("ajuste", "orquestrado", std::slice::from_ref(&b));
        save(&ctx, direto.clone()).unwrap();
        let outro_modo = save(&ctx, orquestrado).unwrap();
        let antes = list(&ctx).unwrap();
        assert_eq!(antes["entregas"][0], outro_modo);

        let conflito = entrega("ajuste", "direto", &[c.clone(), b]);
        assert!(save(&ctx, conflito).is_err());
        assert_eq!(list(&ctx).unwrap(), antes);
        assert!(save(&ctx, entrega("outra", "direto", std::slice::from_ref(&a))).is_err());

        let revisado = save(&ctx, direto).unwrap();
        assert_eq!(
            list(&ctx).unwrap(),
            json!({"entregas": [revisado, outro_modo]})
        );
        save(&ctx, entrega("ajuste", "direto", &[c])).unwrap();
        assert!(save(&ctx, entrega("outra", "direto", &[a])).is_ok());
    }

    #[test]
    fn aceita_zero_explicito_e_so_normaliza_por_tokens_em_entregas_aceitas() {
        let (_dir, ctx, _) = banco();
        let mut dados = entrega("ajuste", "direto", &[]);
        dados["estetica"] = json!(7.5);
        dados["tokens_externos"] = json!(0);
        dados["tokens_retrabalho"] = json!(0);
        let salvo = save(&ctx, dados.clone()).unwrap();
        assert_eq!(salvo["qualidade"], 21.5 / 3.0);
        assert_eq!(salvo["tokens"], 0);
        assert_eq!(salvo["tokens_retrabalho"], 0);
        assert!(salvo["pontos_por_mil"].is_null());

        dados["aceita"] = json!(false);
        dados["tokens_externos"] = json!(50);
        let salvo = save(&ctx, dados).unwrap();
        assert_eq!(salvo["tokens"], 50);
        assert!(salvo["pontos_por_mil"].is_null());
    }

    #[test]
    fn rejeita_campos_invalidos_ids_inexistentes_e_retrabalho_acima_do_total() {
        let (_dir, ctx, conn) = banco();
        let id = execucao(&conn, 1, "concluida", Some(60), Some(40));
        let base = entrega("ajuste", "direto", std::slice::from_ref(&id));
        for (campo, valor) in [
            ("tarefa", json!(" ")),
            ("modo", json!("outro")),
            ("funcional", json!(8.5)),
            ("estetica", json!(11)),
            ("usabilidade", json!(-1)),
            ("aceita", json!(1)),
            ("minutos_usuario", json!(-1)),
            ("rodadas_agente", Value::Null),
            ("intervencoes_usuario", json!(0.5)),
            ("tokens_externos", json!(-1)),
            ("tokens_retrabalho", json!(151)),
            ("observacoes", json!("á".repeat(2001))),
            ("execucoes", json!(["id inválido"])),
            ("execucoes", json!([format!("{:064x}", 2)])),
            ("execucoes", json!([id, id])),
        ] {
            let mut invalido = base.clone();
            invalido[campo] = valor;
            assert!(save(&ctx, invalido).is_err(), "{campo}");
        }
        assert_eq!(list(&ctx).unwrap(), json!({"entregas": []}));
        let mut valido = base;
        valido["observacoes"] = json!("á".repeat(2000));
        assert!(save(&ctx, valido).is_ok());
    }
}
