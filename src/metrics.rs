use crate::{Context, executions::Error, panel_files};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ops::AddAssign;

type Result<T> = std::result::Result<T, Error>;

fn db<T>(result: rusqlite::Result<T>) -> Result<T> {
    result.map_err(|_| Error::Internal)
}

fn connection(ctx: &Context) -> Result<Connection> {
    panel_files::store(ctx).map_err(|_| Error::Internal)
}

pub(crate) fn initialize(ctx: &Context) -> std::result::Result<(), String> {
    create_table(&panel_files::store(ctx)?).map_err(|_| panel_files::DATABASE_ERROR.into())
}

fn create_table(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS avaliacoes (
            execucao_id TEXT PRIMARY KEY,
            aprovada INTEGER NOT NULL CHECK(aprovada IN(0,1))
        );",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EvaluationInput {
    pub aprovada: bool,
}

#[derive(Serialize)]
pub(crate) struct Evaluation {
    execucao_id: String,
    aprovada: bool,
}

pub(crate) fn evaluation(ctx: &Context, id: &str) -> Result<Option<bool>> {
    db(connection(ctx)?
        .query_row(
            "SELECT aprovada FROM avaliacoes WHERE execucao_id=?1",
            [id],
            |row| row.get(0),
        )
        .optional())
}

pub(crate) fn evaluate(ctx: &Context, id: String, aprovada: bool) -> Result<Evaluation> {
    save_evaluation(&mut connection(ctx)?, &id, aprovada)?;
    Ok(Evaluation {
        execucao_id: id,
        aprovada,
    })
}

fn save_evaluation(conn: &mut Connection, id: &str, aprovada: bool) -> Result<()> {
    let tx = db(conn.transaction_with_behavior(TransactionBehavior::Immediate))?;
    let status = db(tx
        .query_row("SELECT estado FROM execucoes WHERE id=?1", [id], |row| {
            row.get::<_, String>(0)
        })
        .optional())?
    .ok_or(Error::NotFound)?;
    if status != "concluida" {
        return Err(Error::Conflict(
            "Somente execuções concluídas podem ser avaliadas.",
        ));
    }
    db(tx.execute(
        "INSERT INTO avaliacoes(execucao_id, aprovada) VALUES (?1, ?2)
         ON CONFLICT(execucao_id) DO UPDATE SET aprovada=excluded.aprovada",
        params![id, aprovada],
    ))?;
    db(tx.commit())
}

#[derive(Deserialize, Serialize, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Dimensions {
    cli: Option<String>,
    modelo: Option<String>,
}

#[derive(Default, Serialize)]
struct Counts {
    execucoes: u64,
    sucessos: u64,
    falhas: u64,
    ativas: u64,
    canceladas: u64,
    interrompidas: u64,
}

#[derive(Default, Serialize)]
struct Evaluations {
    aprovadas: u64,
    reprovadas: u64,
    sem_avaliacao: u64,
}

#[derive(Default)]
struct Samples<T> {
    sum: T,
    count: u64,
}

impl<T: AddAssign> Samples<T> {
    fn add(&mut self, value: Option<T>) {
        if let Some(value) = value {
            self.sum += value;
            self.count += 1;
        }
    }

    fn measure<U>(&self, total: u64, value: impl FnOnce(&Self) -> U) -> Measure<U> {
        Measure {
            valor: (self.count > 0).then(|| value(self)),
            sem_dado: total - self.count,
        }
    }

    fn sum(&self, total: u64) -> Measure<T>
    where
        T: Copy,
    {
        self.measure(total, |samples| samples.sum)
    }
}

#[derive(Serialize)]
struct Measure<T> {
    valor: Option<T>,
    sem_dado: u64,
}

#[derive(Default)]
struct Aggregate {
    counts: Counts,
    evaluations: Evaluations,
    duration: Samples<u128>,
    input: Samples<u128>,
    cached: Samples<u128>,
    output: Samples<u128>,
    cost: Samples<f64>,
}

struct Run {
    status: String,
    approved: Option<bool>,
    duration: Option<u64>,
    input: Option<u64>,
    cached: Option<u64>,
    output: Option<u64>,
    cost: Option<f64>,
}

impl Aggregate {
    fn add(&mut self, run: &Run) {
        self.counts.execucoes += 1;
        match run.status.as_str() {
            "concluida" => {
                self.counts.sucessos += 1;
                match run.approved {
                    Some(true) => self.evaluations.aprovadas += 1,
                    Some(false) => self.evaluations.reprovadas += 1,
                    None => self.evaluations.sem_avaliacao += 1,
                }
            }
            "falhou" => self.counts.falhas += 1,
            "pendente" | "executando" | "cancelando" => self.counts.ativas += 1,
            "cancelada" => self.counts.canceladas += 1,
            "interrompida" => self.counts.interrompidas += 1,
            _ => {}
        }
        self.duration.add(run.duration.map(u128::from));
        self.input.add(run.input.map(u128::from));
        self.cached.add(run.cached.map(u128::from));
        self.output.add(run.output.map(u128::from));
        self.cost.add(run.cost);
    }

    fn summary(self) -> Summary {
        let total = self.counts.execucoes;
        Summary {
            counts: self.counts,
            avaliacoes: self.evaluations,
            tempo_medio_ms: self
                .duration
                .measure(total, |samples| samples.sum as f64 / samples.count as f64),
            tokens_entrada: self.input.sum(total),
            tokens_entrada_cache: self.cached.sum(total),
            tokens_saida: self.output.sum(total),
            custo_usd: self.cost.sum(total),
        }
    }
}

#[derive(Serialize)]
struct Summary {
    #[serde(flatten)]
    counts: Counts,
    avaliacoes: Evaluations,
    tempo_medio_ms: Measure<f64>,
    tokens_entrada: Measure<u128>,
    tokens_entrada_cache: Measure<u128>,
    tokens_saida: Measure<u128>,
    custo_usd: Measure<f64>,
}

#[derive(Serialize)]
struct Group {
    #[serde(flatten)]
    dimensions: Dimensions,
    papel: String,
    #[serde(flatten)]
    summary: Summary,
}

#[derive(Serialize)]
pub(crate) struct Report {
    totais: Summary,
    grupos: Vec<Group>,
}

pub(crate) fn report(ctx: &Context) -> Result<Report> {
    db(read_report(&connection(ctx)?))
}

fn read_report(conn: &Connection) -> rusqlite::Result<Report> {
    let mut stmt = conn.prepare(
        "SELECT e.papel, e.candidato, e.estado, a.aprovada, e.duracao_ms,
                e.tokens_entrada, e.tokens_entrada_cache, e.tokens_saida, e.custo_usd
         FROM execucoes AS e
         LEFT JOIN avaliacoes AS a ON a.execucao_id=e.id",
    )?;
    let mut rows = stmt.query([])?;
    let mut totals = Aggregate::default();
    let mut groups = BTreeMap::<(Dimensions, String), Aggregate>::new();
    while let Some(row) = rows.next()? {
        let candidate = row.get::<_, String>(1)?;
        let dimensions = serde_json::from_str::<Dimensions>(&candidate).unwrap_or_default();
        let nonnegative = |index| -> rusqlite::Result<Option<u64>> {
            Ok(row
                .get::<_, Option<i64>>(index)?
                .and_then(|n| n.try_into().ok()))
        };
        let run = Run {
            status: row.get(2)?,
            approved: row.get(3)?,
            duration: nonnegative(4)?,
            input: nonnegative(5)?,
            cached: nonnegative(6)?,
            output: nonnegative(7)?,
            cost: row
                .get::<_, Option<f64>>(8)?
                .filter(|n| n.is_finite() && *n >= 0.0),
        };
        totals.add(&run);
        groups
            .entry((dimensions, row.get(0)?))
            .or_default()
            .add(&run);
    }
    Ok(Report {
        totais: totals.summary(),
        grupos: groups
            .into_iter()
            .map(|((dimensions, papel), aggregate)| Group {
                dimensions,
                papel,
                summary: aggregate.summary(),
            })
            .collect(),
    })
}
