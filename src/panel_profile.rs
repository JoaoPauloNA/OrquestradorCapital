use crate::{Context, IO_ERROR, ToolResult, validation};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

pub(crate) const ROLES: [&str; 9] = [
    "CP",
    "LE",
    "SA",
    "QA1",
    "QA2",
    "REVISOR-VISUAL",
    "REVISOR-PERFORMANCE",
    "REVISOR-SEGURANCA",
    "REVISOR-ACESSIBILIDADE",
];

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    pub papeis: BTreeMap<String, Role>,
    pub limites: Value,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Role {
    pub ativo: bool,
    pub estrategia: Strategy,
    pub fixado: Option<String>,
    pub candidatos: Vec<Candidate>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Strategy {
    #[default]
    Ponderada,
    Prioridade,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Candidate {
    pub id: String,
    pub cli: String,
    pub modelo: String,
    pub esforco: String,
    pub peso: f64,
    pub prioridade: u32,
    pub custo_relativo: Option<f64>,
}

#[derive(Default)]
pub(crate) struct Availability {
    pub listed: bool,
    pub error: Option<String>,
    pub warnings: Vec<String>,
}

impl Profile {
    pub fn from_flow(ctx: &Context) -> Result<Self, String> {
        let current = validation::profile(ctx)?;
        let limites = validation::limits(&current)?;
        let papeis = ROLES
            .into_iter()
            .map(|name| {
                let current = &current[name];
                let text = |key: &str| current[key].as_str().unwrap_or_default().to_owned();
                let cli = text("cli");
                let modelo = text("modelo");
                let inherited_effort = text("esforco");
                let esforco = if effort_name(&inherited_effort) {
                    inherited_effort
                } else {
                    String::new()
                };
                let candidatos = if valid_cli(&cli) && model_name(&modelo) {
                    vec![Candidate {
                        id: "atual".to_owned(),
                        cli,
                        modelo,
                        esforco,
                        peso: 100.0,
                        prioridade: 1,
                        custo_relativo: None,
                    }]
                } else {
                    Vec::new()
                };
                let ativo = !candidatos.is_empty() && (name != "QA2" || current["ativo"] == true);
                (
                    name.to_owned(),
                    Role {
                        ativo,
                        candidatos,
                        ..Role::default()
                    },
                )
            })
            .collect();
        Ok(Self { papeis, limites })
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.limites.is_object() {
            return Err("Limites devem formar um objeto.".into());
        }
        validation::limits(&json!({"limites": self.limites}))?;
        for (name, role) in &self.papeis {
            if !ROLES.contains(&name.as_str()) {
                return Err(format!("Papel desconhecido: {name}."));
            }
            role.validate(name)?;
        }
        Ok(())
    }
}

impl Role {
    fn validate(&self, role: &str) -> Result<(), String> {
        if self.candidatos.len() > 32 {
            return Err(format!("{role}: use até 32 candidatos."));
        }
        let mut ids = HashSet::new();
        for candidate in &self.candidatos {
            candidate.validate(role)?;
            if !ids.insert(candidate.id.as_str()) {
                return Err(format!("{role}: IDs de candidatos devem ser únicos."));
            }
        }
        if let Some(id) = &self.fixado
            && !ids.contains(id.as_str())
        {
            return Err(format!("{role}: o candidato fixado não existe."));
        }
        if self.ativo && self.candidatos.is_empty() {
            return Err(format!(
                "{role}: indique pelo menos um candidato para ativar o papel."
            ));
        }
        if self.ativo && self.fixado.is_none() && self.estrategia == Strategy::Ponderada {
            let sum: f64 = self.candidatos.iter().map(|candidate| candidate.peso).sum();
            if (sum - 100.0).abs() > 0.000_001 {
                return Err(format!("{role}: os pesos devem somar 100%."));
            }
        }
        Ok(())
    }
}

fn valid_cli(cli: &str) -> bool {
    matches!(cli, "codex" | "claude" | "agy")
}

fn token(value: &str, max: usize) -> bool {
    value.len() <= max
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:/@+-".contains(&byte))
}

fn looks_like_credential(value: &str) -> bool {
    ["sk-", "sk_", "ghp_", "github_pat_", "xox", "AIza"]
        .iter()
        .any(|prefix| value.starts_with(prefix))
}

fn effort_name(value: &str) -> bool {
    value.is_empty()
        || (value.len() <= 24
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
            && !looks_like_credential(value))
}

fn model_name(value: &str) -> bool {
    value.len() <= 160
        && value.trim() == value
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.:/@[]()-+ ".contains(&byte))
        && !looks_like_credential(value)
}

impl Candidate {
    fn validate(&self, role: &str) -> Result<(), String> {
        if !token(&self.id, 100)
            || looks_like_credential(&self.id)
            || !valid_cli(&self.cli)
            || !model_name(&self.modelo)
            || !effort_name(&self.esforco)
        {
            return Err(format!(
                "{role}: confira ID, CLI, modelo e esforço do candidato."
            ));
        }
        if !(0.0..=100.0).contains(&self.peso) {
            return Err(format!("{role}: o peso deve ficar entre 0 e 100%."));
        }
        if self
            .custo_relativo
            .is_some_and(|cost| !cost.is_finite() || cost < 0.0)
        {
            return Err(format!(
                "{role}: informe custo relativo não negativo ou deixe em branco."
            ));
        }
        Ok(())
    }

    pub fn check(&self, catalog: &Value) -> Availability {
        check_model(catalog, &self.cli, &self.modelo, &self.esforco)
    }
}

pub(crate) fn check_model(
    catalog: &Value,
    provider: &str,
    model_id: &str,
    effort: &str,
) -> Availability {
    if !model_name(model_id) || !effort_name(effort) {
        return Availability {
            listed: false,
            error: Some("Modelo ou esforço inválido.".into()),
            warnings: vec![],
        };
    }
    let mut out = Availability::default();
    let cli = catalog["clis"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|cli| cli["id"] == provider);
    let Some(cli) = cli.filter(|cli| cli["disponivel"] == true) else {
        out.error = Some(format!(
            "CLI {} indisponível para descoberta local.",
            provider
        ));
        return out;
    };
    if cli["origem_cli"]
        .as_str()
        .is_some_and(|source| source != "path")
    {
        out.warnings.push("CLI descoberta fora do PATH. O cliente deve conseguir iniciá-la no ambiente da delegação.".into());
    }
    let model = cli["modelos"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|model| model["id"] == model_id);
    if let Some(model) = model.filter(|model| model["estado"] != "manual") {
        out.listed = true;
        let efforts = model["esforcos"].as_array();
        if !effort.is_empty() {
            if let Some(efforts) = efforts.filter(|options| !options.is_empty()) {
                if !efforts.iter().any(|option| option == effort) {
                    out.error = Some("Esforço fora do catálogo publicado para o modelo.".into());
                    return out;
                }
            } else {
                out.warnings
                    .push("Esforço manual sem confirmação do catálogo.".into());
            }
        }
        out.warnings
            .push("O catálogo não confirma acesso à conta.".into());
    } else if cli["modelos_confirmados"] == true {
        out.error = Some(format!(
            "Modelo {} ausente no catálogo local da CLI {}.",
            model_id, provider
        ));
    } else {
        out.warnings
            .push("Modelo manual sem confirmação do catálogo da CLI.".into());
        if !effort.is_empty() {
            out.warnings
                .push("Esforço manual sem confirmação do catálogo.".into());
        }
    }
    out
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Preview {
    pub perfil: Profile,
    pub papel: String,
    pub amostra: Option<f64>,
}

impl Preview {
    pub fn run(&self, catalog: &Value) -> ToolResult {
        self.perfil.validate()?;
        let role = self
            .perfil
            .papeis
            .get(&self.papel)
            .ok_or("Papel não configurado.")?;
        if self
            .amostra
            .is_some_and(|sample| !(0.0..100.0).contains(&sample))
        {
            return Err("A amostra deve ser maior ou igual a zero e inferior a 100.".into());
        }
        if !role.ativo {
            return Ok(json!({
                "papel": self.papel, "candidato": null, "motivo": "Papel desativado no painel.",
                "elegiveis": [], "indisponiveis": [], "avisos": []
            }));
        }
        let availability = role
            .candidatos
            .iter()
            .map(|candidate| candidate.check(catalog))
            .collect::<Vec<_>>();
        let mut available = Vec::new();
        let mut unavailable = Vec::new();
        for (candidate, check) in role.candidatos.iter().zip(&availability) {
            if let Some(error) = &check.error {
                unavailable.push(json!({"id": candidate.id, "motivo": error}));
            } else {
                available.push(candidate);
            }
        }

        let (selection, reason, sample) = if let Some(pin) = &role.fixado {
            (
                role.candidatos.iter().position(|c| &c.id == pin),
                "Candidato fixado.",
                None,
            )
        } else if role.estrategia == Strategy::Prioridade {
            let (index, reason) = by_priority(&role.candidatos);
            (index, reason, None)
        } else {
            let sample = match self.amostra {
                Some(sample) => sample,
                None => random_percent()?,
            };
            (
                by_weight(&role.candidatos, sample),
                "Faixa percentual sorteada.",
                Some(sample),
            )
        };
        let mut warnings = Vec::new();
        let mut selected = None;
        let mut reason = reason.to_owned();
        if let Some(index) = selection {
            let check = &availability[index];
            if let Some(error) = &check.error {
                let id = &role.candidatos[index].id;
                reason = format!(
                    "{reason} Candidato {id} indisponível. {error} Nenhuma substituição selecionada."
                );
            } else {
                selected = Some(&role.candidatos[index]);
                warnings.extend(check.warnings.iter().cloned());
            }
        }
        Ok(json!({
            "papel": self.papel, "candidato": selected, "motivo": reason, "amostra": sample,
            "elegiveis": available, "indisponiveis": unavailable, "avisos": warnings
        }))
    }
}

fn random_percent() -> Result<f64, String> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|_| IO_ERROR)?;
    let random = u64::from_ne_bytes(bytes) >> 11;
    Ok((random as f64 / (1_u64 << 53) as f64) * 100.0)
}

fn by_weight(candidates: &[Candidate], sample: f64) -> Option<usize> {
    let mut threshold = 0.0;
    let mut last = None;
    for (index, candidate) in candidates.iter().enumerate() {
        if candidate.peso == 0.0 {
            continue;
        }
        last = Some(index);
        threshold += candidate.peso;
        if sample < threshold {
            return Some(index);
        }
    }
    last
}

fn by_priority(candidates: &[Candidate]) -> (Option<usize>, &'static str) {
    let Some(minimum) = candidates
        .iter()
        .map(|candidate| candidate.prioridade)
        .min()
    else {
        return (None, "Nenhum candidato.");
    };
    let same_priority = || {
        candidates
            .iter()
            .enumerate()
            .filter(|(_, c)| c.prioridade == minimum)
    };
    if same_priority().count() == 1 {
        return (same_priority().next().map(|(i, _)| i), "Maior prioridade.");
    }
    if same_priority().all(|(_, candidate)| candidate.custo_relativo.is_some()) {
        let chosen = same_priority().min_by(|(_, a), (_, b)| {
            a.custo_relativo
                .unwrap()
                .total_cmp(&b.custo_relativo.unwrap())
        });
        (
            chosen.map(|(index, _)| index),
            "Maior prioridade, menor custo relativo informado; em empate vale a ordem da lista.",
        )
    } else {
        (
            same_priority().next().map(|(i, _)| i),
            "Maior prioridade e ordem da lista. Há custo relativo desconhecido no empate.",
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Apply {
    pub perfil: Profile,
    #[serde(default)]
    pub escolhas: BTreeMap<String, String>,
}

impl Apply {
    pub fn choices(
        &self,
        catalog: &Value,
    ) -> Result<(BTreeMap<&str, &Candidate>, Vec<String>), String> {
        self.perfil.validate()?;
        for role in self.escolhas.keys() {
            if !self
                .perfil
                .papeis
                .get(role)
                .is_some_and(|value| value.ativo)
            {
                return Err(format!(
                    "{role}: seleção para papel inativo ou desconhecido."
                ));
            }
        }
        let mut selections = BTreeMap::new();
        let mut warnings = Vec::new();
        for (name, role) in self.perfil.papeis.iter().filter(|(_, role)| role.ativo) {
            let explicit = self.escolhas.get(name);
            if explicit
                .zip(role.fixado.as_ref())
                .is_some_and(|(chosen, pinned)| chosen != pinned)
            {
                return Err(format!("{name}: a escolha difere do candidato fixado."));
            }
            let id = explicit
                .or(role.fixado.as_ref())
                .ok_or_else(|| format!("{name}: confirme explicitamente um candidato."))?;
            let candidate = role
                .candidatos
                .iter()
                .find(|candidate| &candidate.id == id)
                .ok_or_else(|| format!("{name}: candidato não encontrado."))?;
            let check = candidate.check(catalog);
            if let Some(error) = check.error {
                return Err(format!("{name}: {error} A escolha foi preservada."));
            }
            warnings.extend(check.warnings.into_iter().map(|w| format!("{name}: {w}")));
            selections.insert(name.as_str(), candidate);
        }
        Ok((selections, warnings))
    }
}
