"use strict";

const headings = {
  CP: ["Coordenação do projeto", "Define a arquitetura e a linguagem de programação com você. Prepara o brief e conduz a conferência final."],
  LE: ["Liderança de execução", "Coordena a execução conforme o que foi definido e valida a entrega."],
  SA: ["Subagente autor", "Implementa o que foi acordado e testa a entrega."],
  QA1: ["Primeira revisão", "Revisa a versão congelada da entrega e pode recomendar ajustes."],
  QA2: ["Segunda revisão", "Revisa a entrega após o relatório final da liderança e pode recomendar ajustes."],
  "REVISOR-VISUAL": ["Revisão visual", "Configuração para a revisão visual do projeto."],
  "REVISOR-PERFORMANCE": ["Revisão de desempenho", "Configuração para a revisão de desempenho."],
  "REVISOR-SEGURANCA": ["Revisão de segurança", "Configuração para a revisão de segurança."],
  "REVISOR-ACESSIBILIDADE": ["Revisão de acessibilidade", "Configuração para a revisão de acessibilidade."],
};

const limitLabels = {
  delegados_simultaneos: "Delegados simultâneos",
  rodadas_qa1: "Rodadas de QA1",
  correcoes_le: "Correções do LE",
  analises_qa2: "Análises de QA2",
  reserva_prazo_segundos: "Prazo da reserva (segundos)",
  orcamento_tokens: "Orçamento do projeto em tokens",
  orcamento_centavos_usd: "Orçamento em centavos de dólar",
};

const rolePresets = [
  { id: "codex", cp: "codex", sa: ["claude", "sonnet"], qa: ["codex", "gpt-6.2-sol"] },
  { id: "claude", cp: "claude", sa: ["codex", "gpt-6.2-sol"], qa: ["claude", "sonnet"] },
];
const presetRoles = ["CP", "SA", "LE", "QA1"];
const cliLabels = { codex: "Codex CLI", claude: "Claude Code", agy: "Antigravity (agy)" };
const catalogStates = {
  listado: "Listagem local",
  manual: "Opções manuais",
  indisponivel: "Indisponível",
  erro: "Falha na consulta",
};
const catalogSources = {
  codex_app_server: "Codex app-server",
  agy_models: "Comando agy models",
  claude_agent_sdk: "Claude Agent SDK",
  aliases_documentados: "Aliases documentados",
  nenhuma: "Nenhuma",
};
const cliSources = {
  path: "PATH",
  app_macos: "Aplicativo macOS",
  instalacao_local: "Instalação local",
  claude_desktop: "Claude Desktop",
};
const percent = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 6 });
const byId = (id) => document.getElementById(id);
const screen = byId("screen");
const roleList = byId("role-list");
const dialog = byId("apply-dialog");
const applyFields = byId("apply-fields");
const manualChoice = "__manual__";

const executionStates = {
  pendente: "Na fila",
  executando: "Em execução",
  cancelando: "Cancelando",
  concluida: "Concluída",
  falhou: "Falhou",
  cancelada: "Cancelada",
  interrompida: "Interrompida",
};
const activeExecutionStates = new Set(["pendente", "executando", "cancelando"]);
const cancellableExecutionStates = new Set(["pendente", "executando"]);
const taskMaxBytes = 64 * 1024;
const taskEncoder = new TextEncoder();
const wholeNumber = new Intl.NumberFormat("pt-BR");
const localTimestamp = new Intl.DateTimeFormat("pt-BR", { dateStyle: "short", timeStyle: "medium" });
const usd = new Intl.NumberFormat("pt-BR", { style: "currency", currency: "USD", maximumFractionDigits: 8 });
const executions = {
  role: "",
  candidate: "",
  task: "",
  preview: null,
  composeAction: "",
  retryStart: false,
  feedback: "",
  error: "",
  items: null,
  older: [],
  latestCursor: null,
  olderCursor: undefined,
  loadingOlder: false,
  historyError: "",
  historyRequest: null,
  historyVersion: 0,
  historyTimer: null,
  selected: null,
  detail: null,
  detailError: "",
  detailRequest: null,
  cancelling: "",
  cancelError: "",
  evaluating: "",
  evaluationError: "",
};

const projectMetrics = {
  report: null,
  error: "",
  timer: null,
  loading: false,
};

const qualityModes = { direto: "Direto", orquestrado: "Orquestrado" };
const qualityDimensions = [
  ["funcional", "Funcional"],
  ["estetica", "Estética"],
  ["usabilidade", "Usabilidade"],
];
const qualityCounts = [
  ["minutos_usuario", "Minutos do usuário", "Deixe em branco se o tempo for desconhecido."],
  ["rodadas_agente", "Rodadas do agente", "Conte as rodadas de execução e revisão."],
  ["intervencoes_usuario", "Intervenções do usuário", "Conte pedidos de ajuste e outras intervenções."],
  ["tokens_externos", "Tokens fora do histórico", "Some entrada e saída de todas as chamadas externas. Use 0 se não houve chamadas e deixe em branco se o total for desconhecido."],
  ["tokens_retrabalho", "Tokens de retrabalho", "Opcional. Informe a parte do total usada em correções e novas tentativas."],
];
const quality = {
  deliveries: null,
  task: "",
  draft: { modo: "direto" },
  selected: new Set(),
  editing: false,
  saving: false,
  message: "",
  error: "",
  listError: "",
  listRequest: null,
  timer: null,
  history: null,
  cursor: null,
  loadingHistory: false,
  historyError: "",
};

const state = {
  view: "roles",
  role: null,
  roles: [],
  draft: null,
  saved: "",
  catalog: { clis: [] },
  csrf: "",
  busy: null,
  preview: null,
  expanded: new Set(),
  manualModels: new Set(),
  presetUndo: null,
};

function escape(value) {
  const entities = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };
  return String(value ?? "").replace(/[&<>"']/g, (character) => entities[character]);
}

function option(value, text, selected) {
  return `<option value="${escape(value)}"${value === selected ? " selected" : ""}>${escape(text)}</option>`;
}

function cliName(id) {
  return cliLabels[id] ?? id;
}

function providerFor(id) {
  return state.catalog.clis.find((provider) => provider.id === id);
}

function modelFor(candidate) {
  return providerFor(candidate.cli)?.modelos?.find((model) => model.id === candidate.modelo);
}

function roleConfig() {
  return state.draft.papeis[state.role];
}

function candidateKey(id) {
  return `${state.role}/${id}`;
}

function candidateName(candidate) {
  return [cliName(candidate.cli), candidate.modelo, candidate.esforco].filter(Boolean).join(" · ")
    || "Candidato sem modelo";
}

function accessLabel(model) {
  return model.acesso === "nao_verificado" ? "Acesso da conta não verificado" : model.acesso;
}

function snapshot() {
  return JSON.stringify(state.draft);
}

function messages(success = "", error = "") {
  for (const [id, text] of [["notice", success], ["error", error]]) {
    const element = byId(id);
    element.hidden = !text;
    element.textContent = text;
  }
}

async function api(path, method = "GET", payload) {
  const headers = { Accept: "application/json" };
  if (method !== "GET") {
    headers["Content-Type"] = "application/json";
    headers["X-CSRF-Token"] = state.csrf;
  }
  let response;
  try {
    response = await fetch(path, {
      method,
      headers,
      body: payload === undefined ? undefined : JSON.stringify(payload),
      cache: "no-store",
    });
  } catch {
    throw new Error("Falha na conexão com o painel local.");
  }
  let result;
  try {
    result = await response.json();
  } catch {
    throw new Error(`Resposta inválida do painel (HTTP ${response.status}).`);
  }
  if (!response.ok) {
    const error = new Error(result.erro ?? `Falha na solicitação (HTTP ${response.status}).`);
    error.status = response.status;
    throw error;
  }
  return result;
}

async function bootstrap() {
  byId("retry").hidden = true;
  byId("loading-message").textContent = "Carregando configuração local…";
  messages();
  try {
    const data = await api("/api/painel");
    state.roles = data.papeis;
    state.role = data.papeis[0] ?? null;
    state.draft = data.perfil;
    state.saved = snapshot();
    state.catalog = data.catalogo;
    state.csrf = data.csrf;
    const project = byId("project-name");
    project.textContent = data.projeto.split("/").filter(Boolean).at(-1) ?? data.projeto;
    project.title = data.projeto;
    byId("loading").hidden = true;
    byId("navigation").hidden = false;
    byId("topbar").hidden = false;
    screen.hidden = false;
    render();
  } catch (error) {
    byId("loading-message").textContent = "Não foi possível carregar o projeto.";
    byId("retry").hidden = false;
    messages("", error.message);
  }
}

function syncActions() {
  const dirty = snapshot() !== state.saved;
  const status = byId("save-status");
  status.textContent = dirty ? "Alterações pendentes de salvar" : "Perfil sem alterações pendentes";
  status.classList.toggle("is-dirty", dirty);

  byId("save").disabled = !dirty || state.busy !== null;
  byId("save").textContent = state.busy === "save" ? "Salvando…" : "Salvar perfil";
  byId("apply").disabled = state.busy !== null;
  byId("confirm-apply").disabled = state.busy === "apply";
  byId("confirm-apply").textContent = state.busy === "apply" ? "Gravando…" : "Gravar papeis.toml";
  byId("cancel-apply").disabled = state.busy === "apply";
  byId("close-apply").disabled = state.busy === "apply";

  for (const button of screen.querySelectorAll("[data-role-preset], #undo-role-preset")) {
    button.disabled = state.busy !== null;
  }
  const refresh = byId("refresh-catalog");
  if (refresh) {
    refresh.disabled = state.busy !== null;
    refresh.textContent = state.busy === "refresh" ? "Atualizando…" : "Atualizar catálogo";
  }
  const preview = byId("preview");
  if (preview) {
    preview.disabled = state.busy !== null;
    preview.textContent = state.busy === "preview" ? "Consultando…" : "Gerar prévia";
  }
}

function renderNavigation() {
  for (const button of document.querySelectorAll("[data-view]")) {
    const selected = button.dataset.view === state.view;
    if (selected && state.view !== "roles") button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
    if (button.dataset.view === "roles") button.setAttribute("aria-expanded", String(selected));
  }
  if (state.view !== "roles") {
    roleList.hidden = true;
    return;
  }
  roleList.hidden = false;
  roleList.innerHTML = state.roles.map((role) => {
    const active = state.draft.papeis[role]?.ativo === true;
    return `<button type="button" class="role-button" data-role="${escape(role)}"
      aria-label="${escape(role)} (${active ? "ativo" : "inativo"})"
      ${role === state.role ? 'aria-current="true"' : ""}>
      <span>${escape(role)}</span>
      <span class="role-dot${active ? " is-active" : ""}" aria-hidden="true"></span>
    </button>`;
  }).join("");
}

function render(focusId) {
  renderNavigation();
  if (state.view === "roles") renderRole();
  if (state.view === "catalog") renderCatalog();
  if (state.view === "limits") renderLimits();
  if (state.view === "executions") renderExecutions();
  else clearTimeout(executions.historyTimer);
  if (state.view === "metrics") renderMetrics();
  else clearTimeout(projectMetrics.timer);
  if (state.view === "quality") renderQuality();
  else clearTimeout(quality.timer);
  syncActions();
  if (focusId) byId(focusId)?.focus();
}

function effectiveCandidate(config) {
  if (!config?.ativo) return null;
  const candidates = config.candidatos;
  if (config.fixado) return candidates.find((candidate) => candidate.id === config.fixado);
  if (candidates.length === 1) return candidates[0];
  if (config.estrategia === "ponderada") {
    const weighted = candidates.filter((candidate) => candidate.peso > 0);
    return weighted.length === 1 && weighted[0].peso === 100 ? weighted[0] : null;
  }
  const priority = Math.min(...candidates.map((candidate) => candidate.prioridade));
  const preferred = candidates.filter((candidate) => candidate.prioridade === priority);
  return preferred.length === 1 ? preferred[0] : null;
}

function presetChoices(preset) {
  const config = state.draft.papeis.CP;
  const preferred = effectiveCandidate(config);
  const candidates = (config?.candidatos ?? []).filter((candidate) => candidate.cli === preset.cp && candidate.modelo.trim());
  const retained = candidates.includes(preferred) ? preferred : candidates.length === 1 ? candidates[0] : null;
  const claudeDefault = providerFor("claude")?.modelos?.find((model) => model.padrao === true)?.id ?? "default";
  const cp = retained ? { ...retained, esforco: retained.esforco || "medium" } : {
    cli: preset.cp,
    modelo: preset.cp === "codex" ? "gpt-6.3-astra" : claudeDefault,
    esforco: "medium",
  };
  const author = { cli: preset.sa[0], modelo: preset.sa[1], esforco: "medium" };
  return { CP: cp, SA: author, LE: author, QA1: { cli: preset.qa[0], modelo: preset.qa[1], esforco: "medium" } };
}

function activeRolePreset() {
  const roles = state.draft.papeis;
  const coordination = effectiveCandidate(roles.CP);
  if (!coordination?.modelo) return null;
  return rolePresets.find((preset) => coordination.cli === preset.cp && [
    ["SA", preset.sa], ["LE", preset.sa], ["QA1", preset.qa],
  ].every(([role, [cli, model]]) => {
    const candidate = effectiveCandidate(roles[role]);
    return candidate?.cli === cli && candidate.modelo === model;
  }))?.id ?? null;
}

function presetRoleSnapshot() {
  return JSON.stringify(presetRoles.map((role) => state.draft.papeis[role] ?? null));
}

function canUndoRolePreset() {
  return state.presetUndo?.after === presetRoleSnapshot();
}

function renderRolePresets() {
  const section = byId("role-presets");
  if (!section) return;
  const active = activeRolePreset();
  const descriptions = [["CP", "Coordenação · CP"], ["SA", "Execução · SA e LE"], ["QA1", "Revisão · QA1"]];
  section.innerHTML = `
    <div class="card-heading">
      <h2 id="role-presets-title" tabindex="-1">Arranjos de papéis</h2>
      ${canUndoRolePreset() ? '<button class="button button-subtle" id="undo-role-preset" type="button">Desfazer troca</button>' : ""}
    </div>
    <div class="presets-grid">
      ${rolePresets.map((preset, index) => {
        const selected = preset.id === active;
        const choices = presetChoices(preset);
        if (selected) {
          for (const role of presetRoles) choices[role] = effectiveCandidate(state.draft.papeis[role]);
        }
        return `<article class="preset-option${selected ? " is-selected" : ""}">
          <h3>${index + 1}. CP no ${escape(cliName(preset.cp))}</h3>
          <dl class="preset-roles">${descriptions.map(([role, label]) => {
            const candidate = choices[role];
            const availability = candidateAvailability(candidate);
            const warnings = availability.style ? [availability.label] : [];
            if (role === "SA") {
              const lead = candidateAvailability(choices.LE);
              if (lead.style && lead.label !== availability.label) warnings.push(`LE · ${lead.label}`);
            }
            return `<div><dt>${label}</dt><dd>${escape(candidateName(candidate))}
              ${warnings.length ? `<small>${escape(warnings.join(" · "))}</small>` : ""}
            </dd></div>`;
          }).join("")}</dl>
          <button class="button ${selected ? "button-subtle" : "button-primary"}" id="preset-${preset.id}"
            type="button" data-role-preset="${preset.id}" aria-pressed="${selected}"
            aria-label="Arranjo ${index + 1} · CP no ${escape(cliName(preset.cp))}">
            ${selected ? "Em uso" : "Usar arranjo"}
          </button>
        </article>`;
      }).join("")}
    </div>
    <p class="summary-text preset-hint">Nos dois arranjos, o CP define a arquitetura e a linguagem de programação com você. A troca ativa e fixa um candidato com peso 100% em cada papel acima. As alternativas ficam no perfil em edição.</p>`;
}

function applyRolePreset(presetId) {
  if (state.busy !== null || presetId === activeRolePreset()) return;
  const preset = rolePresets.find((item) => item.id === presetId);
  if (!preset) return;
  const before = presetRoleSnapshot();
  const next = {};
  for (const [role, choice] of Object.entries(presetChoices(preset))) {
    const config = state.draft.papeis[role] ?? { estrategia: "ponderada", candidatos: [] };
    const candidates = config.candidatos.slice();
    let index = candidates.findIndex((item) => item.id === choice.id || (
      !choice.id && item.cli === choice.cli && item.modelo === choice.modelo && item.esforco === choice.esforco
    ));
    if (index < 0 && candidates.length >= 32) {
      messages("", `${role} já tem 32 candidatos. Libere uma vaga nesse papel para usar o arranjo.`);
      return;
    }
    let id = candidates[index]?.id ?? `arranjo-${presetId}`;
    if (index < 0) {
      for (let n = 2; candidates.some((candidate) => candidate.id === id); n++) id = `arranjo-${presetId}-${n}`;
      index = candidates.length;
    }
    candidates[index] = {
      prioridade: 1, custo_relativo: null, ...candidates[index], ...choice, id, peso: 100,
    };
    next[role] = { ...config, ativo: true, fixado: id, candidatos: candidates };
  }
  Object.assign(state.draft.papeis, next);
  state.presetUndo = { before, after: presetRoleSnapshot() };
  invalidatePreview();
  render(`preset-${presetId}`);
  messages("Arranjo selecionado no rascunho.");
}

function undoRolePreset() {
  if (state.busy !== null || !canUndoRolePreset()) return;
  const before = JSON.parse(state.presetUndo.before);
  for (const [index, role] of presetRoles.entries()) {
    if (before[index]) state.draft.papeis[role] = before[index];
    else delete state.draft.papeis[role];
  }
  state.presetUndo = null;
  invalidatePreview();
  render("role-presets-title");
  messages("Troca desfeita no rascunho.");
}

function renderRole() {
  const config = roleConfig();
  const [title, summary] = headings[state.role] ?? [state.role, ""];
  if (!config) {
    screen.innerHTML = `<div class="screen-heading"><h1 id="screen-title" tabindex="-1">Papéis do projeto</h1></div>
      <section class="card role-presets" id="role-presets" aria-labelledby="role-presets-title"></section>`;
    renderRolePresets();
    return;
  }
  const candidates = config.candidatos;
  screen.innerHTML = `
    <header class="screen-heading">
      <div>
        <span class="role-code">${escape(state.role)}</span>
        <h1 id="screen-title" tabindex="-1">${escape(title)}</h1>
        <p>${escape(summary)}</p>
      </div>
      <label class="role-status" for="role-active">
        <input type="checkbox" id="role-active" data-config="ativo"${config.ativo ? " checked" : ""}>
        ${state.role === "QA2" ? "QA2 ativo" : "Incluir na aplicação"}
      </label>
    </header>
    <section class="card role-presets" id="role-presets" aria-labelledby="role-presets-title"></section>
    <div class="dashboard-grid">
      <section class="card" aria-labelledby="strategy-title">
        <div class="card-heading"><h2 id="strategy-title">Seleção de candidato</h2></div>
        <div class="form-grid">
          <div class="field">
            <label for="strategy">Estratégia</label>
            <select id="strategy" data-config="estrategia" aria-describedby="strategy-hint">
              ${option("ponderada", "Distribuição por peso", config.estrategia)}
              ${option("prioridade", "Ordem de prioridade", config.estrategia)}
            </select>
            <small id="strategy-hint">${config.estrategia === "prioridade" ? "Valores menores têm preferência." : "Cada peso define uma faixa da distribuição."}</small>
          </div>
          <div class="field">
            <label for="fixed">Candidato fixado</label>
            <select id="fixed" data-config="fixado" aria-describedby="fixed-hint"></select>
            <small id="fixed-hint">A fixação prevalece sobre a estratégia.</small>
          </div>
        </div>
      </section>
      <section class="card preview" aria-labelledby="preview-title">
        <div class="card-heading">
          <h2 id="preview-title">Recomendação</h2>
          <button class="button button-subtle" type="button" id="preview" data-action="preview">Gerar prévia</button>
        </div>
        <div class="preview-content" id="preview-content" role="status"></div>
      </section>
    </div>
    <section class="card" aria-labelledby="candidates-title">
      <div class="card-heading">
        <div>
          <h2 id="candidates-title">Candidatos</h2>
          <p class="summary-text" id="weight-summary"></p>
        </div>
        <button class="button" type="button" data-action="add" id="add-candidate"${candidates.length >= 32 ? " disabled" : ""}>Adicionar candidato</button>
      </div>
      <div class="candidates">
        ${candidates.length ? candidates.map(renderCandidate).join("") : '<p class="summary-text">Adicione um candidato para configurar este papel.</p>'}
      </div>
    </section>`;
  renderRolePresets();
  syncFixedOptions();
  renderWeightSummary();
  renderPreview();
}

function numberField(id, field, label, value, { min, max, step, placeholder = "", hint = "" }) {
  return `
    <div class="field">
      <label for="${id}">${label}</label>
      <input id="${id}" name="${field}" data-number="${field}" type="number" inputmode="${step === "1" ? "numeric" : "decimal"}"
        min="${min}"${max === undefined ? "" : ` max="${max}"`} step="${step}" value="${escape(value)}"
        ${placeholder ? `placeholder="${escape(placeholder)}"` : ""}${hint ? ` aria-describedby="${id}-hint"` : ""}>
      ${hint ? `<small id="${id}-hint">${escape(hint)}</small>` : ""}
    </div>`;
}

function renderCandidate(candidate, index) {
  const base = `candidate-${index}`;
  const provider = providerFor(candidate.cli);
  const providerOptions = option("", "Selecione uma CLI", candidate.cli) +
    state.catalog.clis.map((item) => option(item.id,
      `${cliName(item.id)}${item.disponivel ? "" : " · indisponível"}`, candidate.cli)).join("") +
    (candidate.cli && !provider ? option(candidate.cli, `${cliName(candidate.cli)} · sem catálogo`, candidate.cli) : "");
  const model = modelFor(candidate);
  const availability = candidateAvailability(candidate);
  const detail = state.expanded.has(candidateKey(candidate.id));
  return `
    <details class="candidate" data-candidate="${escape(candidate.id)}"${detail ? " open" : ""}>
      <summary id="${base}-summary">
        <span class="candidate-title">${escape(candidateName(candidate))}</span>
        <span class="candidate-caption" data-candidate-weight>${candidate.peso === null ? "—" : `${percent.format(candidate.peso)}%`}</span>
        <span class="chip ${availability.style}" data-candidate-availability>${availability.label}</span>
      </summary>
      <div class="candidate-body">
        <div class="form-grid form-grid-three">
          <div class="field">
            <label for="${base}-cli">Provedor / CLI</label>
            <select id="${base}-cli" data-candidate-field="cli">${providerOptions}</select>
          </div>
          ${renderModelControl(candidate, base, provider, model)}
          <div class="field" data-effort>${renderEffortControl(candidate, base, model)}</div>
        </div>
        <div class="form-grid form-grid-three">
          ${numberField(`${base}-peso`, "peso", "Peso (%)", candidate.peso, { min: 0, max: 100, step: "any" })}
          ${numberField(`${base}-prioridade`, "prioridade", "Prioridade", candidate.prioridade, { min: 0, max: 4294967295, step: "1" })}
          ${numberField(`${base}-custo`, "custo_relativo", "Custo relativo", candidate.custo_relativo,
            { min: 0, step: "any", placeholder: "Desconhecido", hint: "Deixe em branco se não souber." })}
        </div>
        <div class="candidate-foot">
          <p data-candidate-description>${escape(availability.detail)}</p>
          <button class="button button-danger button-subtle" type="button" data-action="remove"
            aria-label="Remover ${escape(candidateName(candidate))} (${escape(candidate.id)})">Remover</button>
        </div>
      </div>
    </details>`;
}

function renderModelControl(candidate, base, provider, model) {
  const id = `${base}-modelo`;
  const models = provider?.modelos ?? [];
  if (!candidate.cli || (provider?.modelos_confirmados && !models.length)) {
    const text = candidate.cli ? "Nenhum modelo no catálogo" : "Selecione uma CLI primeiro";
    return `<div class="field"><label for="${id}">Modelo</label>
      <select id="${id}" disabled>
        ${option(candidate.modelo, candidate.modelo || text, candidate.modelo)}
      </select><small>${escape(text)}.</small></div>`;
  }
  const allowManual = provider?.modelos_confirmados !== true;
  const manual = allowManual && (!models.length || state.manualModels.has(candidateKey(candidate.id)) || (!!candidate.modelo && !model));
  const manualInput = `<input id="${id}-manual" data-manual="modelo" type="text"
      maxlength="160" spellcheck="false" placeholder="ID do modelo" value="${escape(candidate.modelo)}">`;
  if (!models.length) {
    return `<div class="field"><label for="${id}-manual">Modelo</label>
      ${manualInput}<small>Catálogo sem confirmação. Informe o ID da CLI.</small></div>`;
  }
  const selected = manual ? manualChoice : candidate.modelo;
  const modelOptions = option("", "Selecione um modelo", selected) +
    models.map((item) => option(item.id, item.id, selected)).join("") +
    (!manual && candidate.modelo && !model ? option(candidate.modelo, `${candidate.modelo} · fora do catálogo`, selected) : "") +
    (allowManual ? option(manualChoice, "Informar ID manualmente", selected) : "");
  return `<div class="field"><label for="${id}">Modelo</label>
    <select id="${id}" data-candidate-field="modelo">${modelOptions}</select>
    ${manual ? `<label for="${id}-manual">ID do modelo</label>${manualInput}` : ""}</div>`;
}

function renderEffortControl(candidate, base, model) {
  const id = `${base}-esforco`;
  const efforts = model?.esforcos ?? [];
  const hint = model?.esforco_padrao ? `Padrão do catálogo: ${model.esforco_padrao}.` : "";
  const effortOptions = option("", "Herdar ou usar padrão", candidate.esforco) +
    efforts.map((effort) => option(effort, effort, candidate.esforco)).join("") +
    (candidate.esforco && !efforts.includes(candidate.esforco)
      ? option(candidate.esforco, `${candidate.esforco} · fora do catálogo`, candidate.esforco) : "");
  const control = efforts.length
    ? `<select id="${id}" data-candidate-field="esforco">${effortOptions}</select>`
    : `<input id="${id}" data-manual="esforco" type="text" maxlength="50" spellcheck="false"
      placeholder="Herdar ou usar padrão" value="${escape(candidate.esforco)}"${candidate.modelo ? "" : " disabled"}>`;
  return `<label for="${id}">Esforço</label>${control}${hint ? `<small>${escape(hint)}</small>` : ""}`;
}

function candidateAvailability(candidate) {
  const provider = providerFor(candidate.cli);
  const model = modelFor(candidate);
  if (!candidate.cli || !candidate.modelo) {
    return { label: "Em edição", style: "", detail: "Selecione uma CLI e um modelo." };
  }
  if (!provider?.disponivel) {
    return { label: "Indisponível", style: "chip-warn", detail: `${cliName(candidate.cli)} indisponível no ambiente do painel.` };
  }
  if (!model && provider.modelos_confirmados === true) {
    return { label: "Fora do catálogo", style: "chip-warn", detail: "O catálogo local da CLI não contém o modelo selecionado." };
  }
  if (candidate.esforco && model?.esforcos?.length && !model.esforcos.includes(candidate.esforco)) {
    return { label: "Esforço inválido", style: "chip-warn", detail: "Selecione um esforço disponível para o modelo." };
  }
  if (!model || model.estado === "manual") {
    return { label: "Modelo manual", style: "chip-warn", detail: "Modelo sem confirmação do catálogo da CLI." };
  }
  return { label: "Listagem local", style: "", detail: accessLabel(model) || "Acesso da conta não verificado." };
}

function syncFixedOptions() {
  const config = roleConfig();
  byId("fixed").innerHTML = option("", "Nenhum", config.fixado ?? "") + config.candidatos.map((candidate) =>
    option(candidate.id, `${candidateName(candidate)} (${candidate.id})`, config.fixado)).join("");
}

function syncCandidateSummary(details, candidate) {
  const title = candidateName(candidate);
  const availability = candidateAvailability(candidate);
  const chip = details.querySelector("[data-candidate-availability]");
  details.querySelector(".candidate-title").textContent = title;
  details.querySelector("[data-candidate-description]").textContent = availability.detail;
  details.querySelector('[data-action="remove"]').setAttribute("aria-label", `Remover ${title} (${candidate.id})`);
  chip.className = `chip ${availability.style}`;
  chip.textContent = availability.label;
  syncFixedOptions();
}

function renderWeightSummary() {
  const summary = byId("weight-summary");
  if (!summary) return;
  const config = roleConfig();
  const total = config.candidatos.reduce((sum, candidate) => sum + (candidate.peso ?? 0), 0);
  const needsTotal = config.ativo && !config.fixado && config.estrategia === "ponderada";
  let text = "";
  if (config.estrategia === "ponderada" && config.candidatos.length) {
    text = config.fixado
      ? `Peso total sem fixação: ${percent.format(total)}%`
      : `Peso total: ${percent.format(total)}%`;
    if (needsTotal && Math.abs(total - 100) > 0.000001) {
      text += " · ajuste para 100% antes de salvar.";
    }
  }
  if (config.estrategia === "prioridade" && config.candidatos.length) {
    text = "O custo relativo desempata quando todos os candidatos empatados têm custo informado.";
  }
  summary.textContent = text;
  summary.hidden = !text;
}

function renderPreview() {
  const container = byId("preview-content");
  if (!container) return;
  const preview = state.preview?.role === state.role ? state.preview.data : null;
  if (!preview) {
    container.innerHTML = '<p>Use a configuração em edição para consultar uma recomendação.</p>';
    return;
  }
  const warnings = preview.avisos ?? [];
  const unavailable = preview.indisponiveis ?? [];
  const eligible = preview.elegiveis?.length ?? 0;
  const sample = typeof preview.amostra === "number" ? ` · amostra ${percent.format(preview.amostra)}%` : "";
  container.innerHTML = `
    <p class="result-title">${preview.candidato ? escape(candidateName(preview.candidato)) : "Nenhum candidato recomendado"}</p>
    <p>${escape(preview.motivo)}</p>
    <p>${eligible} ${eligible === 1 ? "candidato elegível" : "candidatos elegíveis"}${sample}</p>
    ${warnings.map((warning) => `<p>${escape(warning)}</p>`).join("")}
    ${unavailable.length ? `<details><summary>Candidatos indisponíveis (${unavailable.length})</summary>
      <ul>${unavailable.map((item) => `<li>${escape(item.id)} · ${escape(item.motivo)}</li>`).join("")}</ul>
    </details>` : ""}`;
}

function renderCatalog() {
  const providers = state.catalog.clis;
  screen.innerHTML = `
    <header class="screen-heading">
      <div><h1 id="screen-title" tabindex="-1">Catálogo de modelos</h1>
        <p>Disponibilidade e origem das informações coletadas das CLIs locais.</p></div>
      <button class="button" type="button" id="refresh-catalog" data-action="refresh">Atualizar catálogo</button>
    </header>
    <div class="catalog-grid">
      ${providers.length ? providers.map(renderProvider).join("") : '<p class="summary-text">Nenhum catálogo retornado pelo painel.</p>'}
    </div>`;
}

function renderProvider(provider) {
  const models = provider.modelos ?? [];
  const warnings = provider.avisos ?? [];
  return `
    <article class="card">
      <div class="card-heading">
        <h2>${escape(cliName(provider.id))}</h2>
        <span class="chip ${provider.disponivel ? "chip-ok" : "chip-warn"}">
          ${provider.disponivel ? "CLI disponível" : "CLI indisponível"}
        </span>
      </div>
      <dl class="catalog-meta">
        <div><dt>Origem</dt><dd>${escape(catalogSources[provider.origem] ?? provider.origem ?? "Não informada")}</dd></div>
        ${provider.origem_cli ? `<div><dt>CLI</dt><dd>${escape(cliSources[provider.origem_cli] ?? provider.origem_cli)}</dd></div>` : ""}
        <div><dt>Estado</dt><dd>${escape(catalogStates[provider.estado] ?? provider.estado ?? "Não informado")}</dd></div>
      </dl>
      ${warnings.length ? `<ul class="catalog-warnings">${warnings.map((warning) => `<li>${escape(warning)}</li>`).join("")}</ul>` : ""}
      <details class="catalog-models"${models.length ? "" : " open"}>
        <summary>${models.length} ${models.length === 1 ? "opção exibida" : "opções exibidas"}</summary>
        ${models.length ? `<ul class="model-list">${models.map(renderModel).join("")}</ul>` : '<p class="summary-text">Sem modelos disponíveis para exibição.</p>'}
      </details>
    </article>`;
}

function renderModel(model) {
  const efforts = model.esforcos?.length ? `Esforços: ${model.esforcos.join(", ")}` : "";
  const defaultEffort = model.esforco_padrao ? `Padrão: ${model.esforco_padrao}` : "";
  const metadata = [model.estado === "manual" ? "Opção manual" : "", efforts, defaultEffort, accessLabel(model)].filter(Boolean);
  return `<li>
    <strong>${escape(model.id)}${model.padrao ? ' <span class="chip">Modelo padrão</span>' : ""}</strong>
    ${model.descricao ? `<small>${escape(model.descricao)}</small>` : ""}
    ${metadata.length ? `<small>${escape(metadata.join(" · "))}</small>` : ""}
  </li>`;
}

function renderLimits() {
  screen.innerHTML = `
    <header class="screen-heading">
      <div><h1 id="screen-title" tabindex="-1">Limites do fluxo</h1>
        <p>O orçamento soma o histórico desta pasta. Zero desativa o limite. Cada chamada pode ultrapassar o saldo. Com um limite ativo, o motor executa uma tarefa por vez e bloqueia novas chamadas se faltar a métrica de uma tarefa concluída.</p></div>
    </header>
    <section class="card limit-card" aria-label="Limites do projeto">
      <div class="form-grid">
        ${Object.entries(limitLabels).map(([key, label]) =>
          numberField(`limit-${key}`, key, label, state.draft.limites[key] ?? 0,
            { min: key.startsWith("orcamento_") || key === "reserva_prazo_segundos" ? 0 : 1, max: key.startsWith("orcamento_") ? 1000000000 : 1000000, step: "1" })).join("")}
      </div>
    </section>`;
}

function renderMetrics() {
  screen.innerHTML = `
    <header class="screen-heading">
      <div><h1 id="screen-title" tabindex="-1">Desempenho do projeto</h1>
        <p>Compare o desempenho, o custo observado e as avaliações por CLI, modelo e papel.</p></div>
      <button class="button" id="metrics-refresh" type="button">Atualizar</button>
    </header>
    <p class="notice notice-error" id="metrics-error" role="alert" hidden></p>
    <div id="metrics-content"></div>`;
  renderMetricsReport();
}

function metricValue(measure, format) {
  const missing = measure.sem_dado;
  const value = measure.valor === null ? "Sem dados" : format(measure.valor);
  return `<span>${escape(value)}</span>${missing
    ? `<small>${wholeNumber.format(missing)} sem dado</small>` : ""}`;
}

function metricTime(ms) {
  return ms < 1000 ? `${percent.format(ms)} ms` : `${percent.format(ms / 1000)} s`;
}

function metricEvaluations({ aprovadas, reprovadas, sem_avaliacao }) {
  return `<span>${wholeNumber.format(aprovadas)} aprovadas</span>
    <small>${wholeNumber.format(reprovadas)} reprovadas · ${wholeNumber.format(sem_avaliacao)} sem avaliação</small>`;
}

function renderMetricsReport() {
  if (state.view !== "metrics") return;
  setExecutionMessage("metrics-error", projectMetrics.error);
  const container = byId("metrics-content");
  const report = projectMetrics.report;
  if (!report) {
    container.innerHTML = projectMetrics.error ? "" : '<p class="summary-text" role="status">Carregando métricas…</p>';
    return;
  }
  const { totais, grupos } = report;
  const num = (value) => wholeNumber.format(value);
  const tokenMeasure = (measure) => metricValue(measure, num);
  const cost = metricValue(totais.custo_usd, (value) => usd.format(value));
  const outcomes = (item) => `<small>${num(item.canceladas)} canceladas · ${num(item.interrompidas)} interrompidas</small>`;
  const markup = `
    <dl class="metrics-summary" aria-label="Resumo do projeto">
      <div class="card"><dt>Execuções</dt><dd>${num(totais.execucoes)}</dd><dd><small>${num(totais.ativas)} ativas</small></dd></div>
      <div class="card"><dt>Sucessos / falhas</dt><dd>${num(totais.sucessos)} / ${num(totais.falhas)}</dd><dd>${outcomes(totais)}</dd></div>
      <div class="card"><dt>Tempo médio</dt><dd>${metricValue(totais.tempo_medio_ms, metricTime)}</dd></div>
      <div class="card metrics-cost"><dt>Custo registrado (USD)</dt><dd>${cost}</dd></div>
      <div class="card"><dt>Avaliações</dt><dd>${metricEvaluations(totais.avaliacoes)}</dd></div>
    </dl>
    <section class="card metrics-comparison" aria-labelledby="metrics-comparison-title">
      <div class="card-heading"><h2 id="metrics-comparison-title">Histórico comparativo</h2></div>
      ${grupos.length ? `
        <p class="summary-text" id="metrics-coverage">O tempo médio considera as execuções com duração registrada. Os totais de tokens e de custo somam os valores registrados. As lacunas incluem execuções ativas.</p>
        <dl class="metrics-tokens" aria-label="Tokens no projeto">
          <div><dt>Entrada</dt><dd>${tokenMeasure(totais.tokens_entrada)}</dd></div>
          <div><dt>Entrada em cache</dt><dd>${tokenMeasure(totais.tokens_entrada_cache)}</dd></div>
          <div><dt>Saída</dt><dd>${tokenMeasure(totais.tokens_saida)}</dd></div>
        </dl>
        <div class="metrics-table-wrap" tabindex="0" role="region" aria-label="Comparação por CLI, modelo e papel" aria-describedby="metrics-coverage">
          <table class="metrics-table">
            <thead><tr>
              <th scope="col">Modelo / CLI / papel</th><th scope="col">Execuções</th>
              <th scope="col">Sucessos / falhas</th><th scope="col">Tempo médio</th>
              <th scope="col">Tokens de entrada</th><th scope="col">Tokens em cache</th>
              <th scope="col">Tokens de saída</th><th scope="col">Custo (USD)</th><th scope="col">Avaliações</th>
            </tr></thead>
            <tbody>${grupos.map((group) => `
              <tr>
                <th scope="row"><strong>${escape(group.modelo ?? "Modelo desconhecido")}</strong>
                  <small>${escape(group.cli === null ? "CLI desconhecida" : cliName(group.cli))} · ${escape(group.papel)}</small></th>
                <td>${num(group.execucoes)}<small>${num(group.ativas)} ativas</small></td>
                <td>${num(group.sucessos)} / ${num(group.falhas)}${outcomes(group)}</td>
                <td>${metricValue(group.tempo_medio_ms, metricTime)}</td>
                <td>${tokenMeasure(group.tokens_entrada)}</td>
                <td>${tokenMeasure(group.tokens_entrada_cache)}</td>
                <td>${tokenMeasure(group.tokens_saida)}</td>
                <td>${metricValue(group.custo_usd, (value) => usd.format(value))}</td>
                <td>${metricEvaluations(group.avaliacoes)}</td>
              </tr>`).join("")}</tbody>
          </table>
        </div>` : '<p class="execution-empty">As métricas aparecem quando o projeto registra a primeira execução.</p>'}
    </section>`;
  if (container.metricsMarkup === markup) return;
  const previousTable = container.querySelector(".metrics-table-wrap");
  const scrollLeft = previousTable?.scrollLeft ?? 0;
  const focused = previousTable && document.activeElement === previousTable;
  container.innerHTML = markup;
  container.metricsMarkup = markup;
  const table = container.querySelector(".metrics-table-wrap");
  if (table) {
    table.scrollLeft = scrollLeft;
    if (focused) table.focus({ preventScroll: true });
  }
}

async function loadMetrics() {
  if (state.view !== "metrics" || document.hidden || projectMetrics.loading) return;
  clearTimeout(projectMetrics.timer);
  projectMetrics.loading = true;
  try {
    projectMetrics.report = await api("/api/metricas");
    projectMetrics.error = "";
  } catch (error) {
    projectMetrics.error = error.message;
  } finally {
    projectMetrics.loading = false;
    renderMetricsReport();
    if (state.view === "metrics" && !document.hidden) {
      projectMetrics.timer = setTimeout(loadMetrics, projectMetrics.error ? 10000 : 5000);
    }
  }
}

function renderQuality() {
  if (byId("quality-form")) return;
  screen.innerHTML = `
    <header class="screen-heading">
      <div><h1 id="screen-title" tabindex="-1">Qualidade das entregas</h1>
        <p>Registre a tarefa completa, da primeira tentativa à revisão final. Use o mesmo ID e os mesmos critérios nos dois modos.</p></div>
      <button class="button button-primary" id="quality-new" type="button">Nova entrega</button>
    </header>
    <div class="quality-layout">
      <section class="card quality-comparison" aria-labelledby="quality-comparison-title">
        <div class="card-heading">
          <h2 id="quality-comparison-title">Comparar entregas</h2>
          <div class="field">
            <label for="quality-task-filter">Tarefa</label>
            <select id="quality-task-filter"></select>
          </div>
        </div>
        <p class="notice notice-error" id="quality-list-error" role="alert" hidden></p>
        <div id="quality-results"></div>
      </section>
      <section class="card quality-editor" aria-labelledby="quality-editor-title">
        <div class="card-heading"><h2 id="quality-editor-title" tabindex="-1">Registrar entrega</h2></div>
        <p class="summary-text">Cada tarefa tem um registro por modo. Salvar o mesmo par substitui o registro anterior.</p>
        <form id="quality-form">
          <fieldset class="quality-fieldset" aria-labelledby="quality-editor-title">
            <div class="quality-fields">
              <div>
                <div class="form-grid">
                  <div class="field">
                    <label for="quality-tarefa">ID ou nome curto da tarefa</label>
                    <input id="quality-tarefa" name="tarefa" required>
                  </div>
                  <div class="field">
                    <label for="quality-modo">Modo</label>
                    <select id="quality-modo" name="modo" required>
                      ${Object.entries(qualityModes).map(([value, label]) => option(value, label)).join("")}
                    </select>
                  </div>
                </div>
                <section class="quality-form-section" aria-labelledby="quality-grades">
                  <h3 id="quality-grades">Avaliação final</h3>
                  <p class="summary-text">Dê notas de 0 a 10. Deixe estética ou usabilidade em branco quando a dimensão não se aplicar.</p>
                  <div class="form-grid form-grid-three">
                    ${qualityDimensions.map(([key, label]) => qualityNumberField(key, label, "", {
                      score: true, required: key === "funcional", step: key === "funcional" ? "1" : "any",
                    })).join("")}
                    <div class="field">
                      <label for="quality-aceita">Entrega aceita?</label>
                      <select id="quality-aceita" name="aceita" required>
                        ${option("", "Selecione")}${option("true", "Sim")}${option("false", "Não")}
                      </select>
                    </div>
                  </div>
                </section>
                <section class="quality-form-section" aria-labelledby="quality-effort">
                  <h3 id="quality-effort">Esforço e consumo</h3>
                  <div class="form-grid">
                    ${qualityCounts.map(([key, label, hint]) => qualityNumberField(key, label, hint, {
                      required: key === "rodadas_agente" || key === "intervencoes_usuario",
                    })).join("")}
                  </div>
                </section>
                <div class="field quality-form-section">
                  <label for="quality-observacoes">Observações da revisão (QA)</label>
                  <textarea id="quality-observacoes" name="observacoes" maxlength="2000"
                    aria-describedby="quality-observacoes-hint"></textarea>
                  <small id="quality-observacoes-hint">Até 2.000 caracteres. Registre evidências, observações sobre a estética quando aplicável e sugestões de melhoria.</small>
                </div>
              </div>
              <section class="quality-history" aria-labelledby="quality-history-title">
                <div class="card-heading">
                  <h3 id="quality-history-title" tabindex="-1">Execuções vinculadas</h3>
                  <button class="button button-subtle" id="quality-history-refresh" type="button">Atualizar</button>
                </div>
                <p class="summary-text">Selecione pelo ID todas as execuções da tarefa, incluindo revisões e novas tentativas.</p>
                <p class="quality-selection-count" id="quality-selection-count" role="status"></p>
                <div id="quality-selected"></div>
                <p class="notice notice-error" id="quality-history-error" role="alert" hidden></p>
                <p class="summary-text" id="quality-history-status" role="status"></p>
                <ul id="quality-history-list" class="quality-history-list" aria-label="Histórico de execuções" hidden></ul>
                <button class="button button-subtle" id="quality-history-older" type="button" hidden>Carregar anteriores</button>
              </section>
            </div>
          </fieldset>
          <div class="quality-form-footer">
            <p class="notice notice-error" id="quality-save-error" role="alert" hidden></p>
            <p class="notice" id="quality-save-status" role="status" hidden></p>
            <button class="button button-primary" id="quality-save" type="submit">Salvar entrega</button>
          </div>
        </form>
      </section>
    </div>`;
  syncQualityEditor(true);
  renderQualityResults();
  renderQualityHistory();
}

function qualityNumberField(key, label, hint, { score = false, required = false, step = "1" }) {
  const id = `quality-${key}`;
  return `<div class="field">
    <label for="${id}">${label}</label>
    <input id="${id}" name="${key}" type="number" min="0" step="${step}"
      max="${score ? 10 : Number.MAX_SAFE_INTEGER}"${required ? " required" : ""}
      ${hint ? `aria-describedby="${id}-hint"` : ""}>
    ${hint ? `<small id="${id}-hint">${hint}</small>` : ""}
  </div>`;
}

function syncQualityEditor(fill = false) {
  const form = byId("quality-form");
  if (!form) return;
  if (fill) {
    for (const input of form.querySelectorAll("[name]")) {
      input.value = quality.draft[input.name] ?? "";
    }
    byId("quality-tarefa").setCustomValidity("");
    for (const checkbox of byId("quality-history-list").querySelectorAll("input")) {
      checkbox.checked = quality.selected.has(checkbox.value);
    }
    renderQualitySelection();
  }
  form.querySelector("fieldset").disabled = quality.saving;
  byId("quality-tarefa").readOnly = quality.editing;
  byId("quality-modo").disabled = quality.editing;
  byId("quality-editor-title").textContent = quality.editing ? "Editar entrega" : "Registrar entrega";
  byId("quality-save").setAttribute("aria-disabled", String(quality.saving));
  byId("quality-save").textContent = quality.saving ? "Salvando…" : "Salvar entrega";
  byId("quality-new").disabled = quality.saving;
  setExecutionMessage("quality-save-error", quality.error);
  setExecutionMessage("quality-save-status", quality.message);
}

function openQualityEditor(mode) {
  if (quality.saving) return;
  const saved = mode && quality.deliveries?.find((entry) => entry.tarefa === quality.task && entry.modo === mode);
  quality.draft = saved ? { ...saved } : { tarefa: mode ? quality.task : "", modo: mode || "direto" };
  quality.selected = new Set(saved?.execucoes ?? []);
  quality.editing = Boolean(saved);
  quality.error = "";
  quality.message = "";
  syncQualityEditor(true);
  byId("quality-editor-title").focus();
}

function renderQualityResults() {
  const container = byId("quality-results");
  if (!container) return;
  setExecutionMessage("quality-list-error", quality.listError);
  const tasks = [...new Set(quality.deliveries?.map((entry) => entry.tarefa))];
  if (!tasks.includes(quality.task)) quality.task = tasks[0] ?? "";
  const filter = byId("quality-task-filter");
  const options = tasks.length ? tasks.map((task) => option(task, task)).join("")
    : option("", quality.deliveries ? "Nenhuma tarefa" : quality.listError ? "Tarefas indisponíveis" : "Carregando…");
  if (filter.qualityOptions !== options) {
    filter.innerHTML = options;
    filter.qualityOptions = options;
  }
  filter.disabled = !tasks.length;
  filter.value = quality.task;
  const markup = tasks.length ? qualityComparison()
    : quality.listError ? "" : quality.deliveries
      ? '<p class="execution-empty">Registre uma entrega para começar a comparação.</p>'
      : '<p class="summary-text" role="status">Carregando entregas…</p>';
  if (container.qualityMarkup === markup) return;
  const mode = container.contains(document.activeElement) && document.activeElement.dataset.qualityMode;
  container.innerHTML = markup;
  container.qualityMarkup = markup;
  if (mode) {
    (container.querySelector(`[data-quality-mode="${mode}"]`) ?? filter).focus({ preventScroll: true });
  }
}

function qualityComparison() {
  const pair = Object.keys(qualityModes).map((mode) =>
    quality.deliveries.find((entry) => entry.tarefa === quality.task && entry.modo === mode));
  const [direct, orchestrated] = pair;
  const paired = Boolean(direct && orchestrated);
  const sameDimensions = paired && qualityDimensions.every(([key]) =>
    Number.isFinite(direct[key]) === Number.isFinite(orchestrated[key]));
  const number = (value) => Number.isFinite(value) ? wholeNumber.format(value) : "Sem dados";
  const gradeFormat = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 2 });
  const score = (value, fallback = "Sem dados") => Number.isFinite(value) ? `${gradeFormat.format(value)}/10` : fallback;
  const deltas = [];
  if (sameDimensions && pair.every(entry => entry.aceita)) {
    const diff = new Intl.NumberFormat("pt-BR", {signDisplay:"exceptZero", maximumFractionDigits: 2});
    const add = (key, label) => {
      if (pair.every(entry => Number.isFinite(entry[key]))) {
        const delta = orchestrated[key] - direct[key];
        deltas.push(`<div><dt>${label}</dt><dd>${diff.format(delta)}</dd></div>`);
      }
    };
    add("qualidade", "Nota média");
    add("tokens", "Tokens totais");
    add("tokens_retrabalho", "Tokens de retrabalho");
    add("intervencoes_usuario", "Intervenções do usuário");
    add("minutos_usuario", "Minutos do usuário");
  }
  const efficiency = (entry) => entry.aceita && entry.tokens > 0 && Number.isFinite(entry.pontos_por_mil)
    ? entry.pontos_por_mil.toLocaleString("pt-BR", {maximumSignificantDigits: 3}) : "—";
  const rows = [
    ["Aceitação", (entry) => entry.aceita ? "Aceita" : "Não aceita"],
    [paired && !sameDimensions ? "Qualidade individual" : "Qualidade média", (entry) => score(entry.qualidade), true],
    ...qualityDimensions.map(([key, label]) => [label, (entry) => score(entry[key], "Não se aplica")]),
    ["Minutos do usuário", (entry) => number(entry.minutos_usuario)],
    ["Intervenções do usuário", (entry) => number(entry.intervencoes_usuario)],
    ["Rodadas do agente", (entry) => number(entry.rodadas_agente)],
    ["Custo total em tokens", (entry) => number(entry.tokens), true],
    ["Tokens fora do histórico", (entry) => number(entry.tokens_externos)],
    ["Tokens de retrabalho", (entry) => number(entry.tokens_retrabalho)],
    [paired && !sameDimensions ? "Pontos individuais por mil tokens" : "Pontos por mil tokens", efficiency],
    ["Observações da revisão", (entry) => entry.observacoes || "Sem observações"],
  ];
  return `
    ${paired && !sameDimensions ? '<p class="notice quality-pair-note">As dimensões avaliadas diferem. Use as mesmas dimensões nos dois modos para comparar as médias e os pontos por mil tokens.</p>' : ""}
    ${deltas.length ? `<section class="quality-deltas"><h3>Diferença entre os modos</h3><p>Orquestrado menos direto. Um valor positivo indica aumento.</p><dl>${deltas.join("")}</dl></section>` : ""}
    <table class="quality-table" aria-label="Entregas por modo" aria-describedby="quality-comparison-note">
      <thead><tr><th scope="col">Critério</th>${Object.values(qualityModes).map((label) =>
        `<th scope="col">${label}</th>`).join("")}</tr></thead>
      <tbody>${rows.map(([label, value, emphasized]) => `<tr${emphasized ? ' class="quality-key-row"' : ""}>
        <th scope="row">${label}</th>
        ${pair.map((entry) => `<td>${entry ? escape(value(entry)) : label === "Aceitação" ? "Sem registro" : "—"}</td>`).join("")}
      </tr>`).join("")}</tbody>
      <tfoot><tr><th scope="row">Registro</th>${Object.entries(qualityModes).map(([mode, label], index) => `
        <td><button type="button" class="button button-subtle" data-quality-mode="${mode}"
          aria-label="${pair[index] ? "Editar" : "Registrar"} entrega no modo ${label.toLowerCase()}">
          ${pair[index] ? "Editar" : "Registrar"}</button></td>`).join("")}</tr></tfoot>
    </table>
    <p class="summary-text" id="quality-comparison-note">
      O total soma tokens de entrada, saída e chamadas externas. O retrabalho faz parte desse total.
      Os pontos por mil aparecem para entregas aceitas com total conhecido e maior que zero.
      Considere também qualidade, aceitação, tempo e intervenções do usuário.
    </p>`;
}

async function loadQualityDeliveries() {
  if (state.view !== "quality" || document.hidden || quality.saving || quality.listRequest) return;
  clearTimeout(quality.timer);
  const request = api("/api/qualidade");
  quality.listRequest = request;
  try {
    const { entregas } = await request;
    if (!Array.isArray(entregas)) throw new Error("O painel não retornou a lista de entregas.");
    if (quality.listRequest === request) {
      quality.deliveries = entregas;
      quality.listError = "";
    }
  } catch (error) {
    if (quality.listRequest === request) quality.listError = error.message;
  } finally {
    if (quality.listRequest === request) {
      quality.listRequest = null;
      renderQualityResults();
      if (state.view === "quality" && !document.hidden) {
        quality.timer = setTimeout(loadQualityDeliveries, quality.listError ? 10000 : 5000);
      }
    }
  }
}

async function saveQualityDelivery(form) {
  if (quality.saving) return;
  const task = byId("quality-tarefa");
  if (!task.value.trim()) {
    task.setCustomValidity("Informe o ID ou o nome curto da tarefa.");
    task.reportValidity();
    return;
  }
  const payload = {
    tarefa: quality.editing || quality.deliveries?.some((entry) => entry.tarefa === task.value)
      ? task.value : task.value.trim(),
    modo: form.elements.modo.value,
    aceita: form.elements.aceita.value === "true",
    execucoes: [...quality.selected],
    observacoes: form.elements.observacoes.value,
  };
  for (const [key] of [...qualityDimensions, ...qualityCounts]) {
    const input = form.elements[key];
    payload[key] = input.value === "" ? null : input.valueAsNumber;
  }
  quality.saving = true;
  quality.error = "";
  quality.message = "";
  quality.listRequest = null;
  clearTimeout(quality.timer);
  syncQualityEditor();
  try {
    const saved = await api("/api/qualidade", "POST", payload);
    if (saved.tarefa !== payload.tarefa || saved.modo !== payload.modo) {
      throw new Error("O painel não confirmou o registro da entrega.");
    }
    quality.deliveries = [saved, ...(quality.deliveries ?? []).filter((entry) =>
      entry.tarefa !== saved.tarefa || entry.modo !== saved.modo)];
    quality.draft = saved;
    quality.task = saved.tarefa;
    quality.editing = true;
    quality.message = "Entrega salva.";
    syncQualityEditor(true);
    renderQualityResults();
  } catch (error) {
    quality.error = error.message;
  } finally {
    quality.saving = false;
    syncQualityEditor();
    loadQualityDeliveries();
  }
}

function renderQualitySelection() {
  const container = byId("quality-selected");
  if (!container) return;
  const ids = [...quality.selected];
  byId("quality-selection-count").textContent = `${ids.length} ${ids.length === 1 ? "execução selecionada" : "execuções selecionadas"}`;
  container.innerHTML = ids.length ? `<ul class="quality-selected-list" aria-label="IDs vinculados">
    ${ids.map((id) => `<li><code>${escape(id)}</code>
      <button type="button" class="button button-subtle" data-quality-remove="${escape(id)}"
        aria-label="Remover execução ${escape(id)}">Remover</button></li>`).join("")}</ul>` : "";
}

function renderQualityHistory() {
  const list = byId("quality-history-list");
  if (!list) return;
  const refresh = byId("quality-history-refresh");
  const older = byId("quality-history-older");
  refresh.setAttribute("aria-disabled", String(quality.loadingHistory));
  older.setAttribute("aria-disabled", String(quality.loadingHistory));
  if (!quality.cursor && document.activeElement === older) refresh.focus();
  older.hidden = !quality.cursor;
  setExecutionMessage("quality-history-error", quality.historyError);
  setExecutionMessage("quality-history-status", quality.loadingHistory ? "Carregando histórico…"
    : quality.history?.length === 0 ? "Nenhuma execução no histórico." : "");
  if (list.qualityHistory === quality.history) return;
  list.qualityHistory = quality.history;
  const focusedId = list.contains(document.activeElement) ? document.activeElement.value : null;
  list.innerHTML = (quality.history ?? []).map((run) => `<li>
    <label class="execution-row quality-history-row">
      <input type="checkbox" value="${escape(run.id)}" data-quality-execution ${quality.selected.has(run.id) ? "checked" : ""}>
      <span><strong><code>${escape(run.id)}</code></strong>
        <small>${escape([run.papel, run.candidato?.modelo, executionTime(run.criada_em)].filter(Boolean).join(" · "))}</small>
        <small>${executionStatus(run)}</small></span>
    </label>
  </li>`).join("");
  list.hidden = !quality.history?.length;
  if (focusedId) {
    const input = [...list.querySelectorAll("input")].find((item) => item.value === focusedId);
    (input ?? refresh).focus({ preventScroll: true });
  }
}

async function loadQualityHistory(cursor = null) {
  if (quality.loadingHistory) return;
  quality.loadingHistory = true;
  quality.historyError = "";
  renderQualityHistory();
  try {
    const path = cursor ? `/api/execucoes?antes=${encodeURIComponent(cursor)}` : "/api/execucoes";
    const { execucoes, anterior } = await api(path);
    const items = cursor ? quality.history : [];
    const byExecutionId = new Map([...items, ...execucoes].map((run) => [run.id, run]));
    quality.history = [...byExecutionId.values()];
    quality.cursor = anterior;
  } catch (error) {
    quality.historyError = error.message;
  } finally {
    quality.loadingHistory = false;
    renderQualityHistory();
  }
}

function renderExecutions() {
  screen.innerHTML = `
    <header class="screen-heading">
      <div><h1 id="screen-title" tabindex="-1">Execuções</h1>
        <p>Envie uma tarefa a um papel do projeto e acompanhe o resultado.</p></div>
    </header>
    <div class="execution-grid">
      <section class="card" aria-labelledby="execution-compose-title">
        <div class="card-heading"><h2 id="execution-compose-title">Nova tarefa</h2></div>
        <form class="execution-form" id="execution-form">
          <div class="form-grid">
            <div class="field">
              <label for="execution-role">Papel</label>
              <select id="execution-role" required></select>
            </div>
            <div class="field">
              <label for="execution-candidate">Candidato</label>
              <select id="execution-candidate"></select>
            </div>
          </div>
          <p class="summary-text" id="execution-profile-note"></p>
          <div class="field">
            <label for="execution-task">Tarefa</label>
            <textarea id="execution-task" rows="8" required autocomplete="off" spellcheck="false" aria-describedby="execution-task-hint"></textarea>
            <small id="execution-task-hint">Até 64 KiB de texto.</small>
          </div>
          <div class="execution-actions">
            <button class="button button-primary" type="submit" id="execution-preview">Revisar execução</button>
          </div>
        </form>
        <p class="notice execution-feedback" id="execution-feedback" role="status" hidden></p>
        <p class="notice notice-error execution-feedback" id="execution-error" role="alert" hidden></p>
        <div class="execution-review" id="execution-review" hidden></div>
      </section>
      <section class="card" aria-labelledby="execution-history-title">
        <div class="card-heading">
          <h2 id="execution-history-title">Histórico</h2>
          <button class="button button-subtle" type="button" id="execution-refresh">Atualizar</button>
        </div>
        <p class="notice notice-error" id="execution-history-error" role="alert" hidden></p>
        <div id="execution-history"></div>
        <div id="execution-detail"></div>
      </section>
    </div>`;
  byId("execution-task").value = executions.task;
  syncExecutionProfile();
  syncExecutionCompose();
  renderExecutionHistory();
  renderExecutionDetail();
}

function syncExecutionProfile() {
  const profile = JSON.parse(state.saved);
  const roles = state.roles.filter((role) => profile.papeis[role]?.ativo);
  const locked = executions.composeAction || executions.retryStart;
  if (!roles.includes(executions.role) && !locked) {
    executions.role = roles.includes(state.role) ? state.role : (roles[0] ?? "");
    executions.candidate = "";
    executions.preview = null;
  }
  byId("execution-role").innerHTML = roles.length ? roles.map((role) => {
    const [title] = headings[role] ?? [role];
    return option(role, title === role ? role : `${role} · ${title}`, executions.role);
  }).join("") : option("", "Nenhum papel ativo", "");
  const config = profile.papeis[executions.role];
  const candidates = (config?.candidatos ?? []).filter((candidate) => !config.fixado || candidate.id === config.fixado);
  if (!candidates.some((candidate) => candidate.id === executions.candidate) && !locked) {
    executions.candidate = "";
  }
  byId("execution-candidate").innerHTML = option("",
    config?.fixado ? "Candidato fixado pelo perfil" : "Automático pelo perfil", executions.candidate)
    + candidates.map((candidate) => option(candidate.id,
      `${candidateName(candidate)} (${candidate.id})`, executions.candidate)).join("");
  byId("execution-profile-note").textContent = roles.length
    ? "A seleção usa o perfil salvo no projeto."
    : "Ative um papel e salve o perfil para executar uma tarefa.";
}

function setExecutionMessage(id, message) {
  const element = byId(id);
  if (!element) return;
  if (element.textContent !== message) element.textContent = message;
  element.hidden = !message;
}

function executionMetadata(values) {
  return `<dl class="execution-meta">${values.map(([label, value]) =>
    `<div><dt>${escape(label)}</dt><dd>${escape(value)}</dd></div>`).join("")}</dl>`;
}

function syncExecutionCompose(focus) {
  if (state.view !== "executions") return;
  const locked = Boolean(executions.composeAction || executions.retryStart);
  for (const id of ["execution-role", "execution-candidate", "execution-task", "execution-preview"]) {
    byId(id).disabled = locked || !executions.role;
  }
  byId("execution-preview").disabled ||= Boolean(executions.preview) || !executions.task.trim();
  byId("execution-preview").textContent = executions.composeAction === "preview" ? "Consultando…" : "Revisar execução";
  setExecutionMessage("execution-feedback", executions.feedback);
  setExecutionMessage("execution-error", executions.error);
  const container = byId("execution-review");
  const review = executions.preview;
  container.hidden = !review;
  container.innerHTML = review ? `
    <h3 id="execution-review-title" tabindex="-1">Confirme a execução</h3>
    ${executionMetadata([
      ["Papel", review.papel], ["CLI", cliName(review.candidato.cli)],
      ["Modelo", review.candidato.modelo], ["Esforço", review.candidato.esforco],
      ["Candidato", review.candidato.id],
    ])}
    <p class="summary-text">${escape(review.motivo)}</p>
    ${(review.avisos ?? []).map((warning) => `<p class="summary-text">${escape(warning)}</p>`).join("")}
    <p class="execution-quota">A execução usa a conta ou a chave configurada na CLI e pode consumir sua cota ou gerar cobranças. Consulte o provedor para verificar saldo e franquia.</p>
    <div class="execution-actions">
      <button class="button" type="button" id="execution-discard"${locked ? " disabled" : ""}>Voltar à tarefa</button>
      <button class="button button-primary" type="button" id="execution-start"${executions.composeAction ? " disabled" : ""}>
        ${executions.composeAction === "start" ? "Iniciando…" : executions.retryStart ? "Repetir confirmação" : "Confirmar e iniciar"}
      </button>
    </div>` : "";
  if (focus) byId(focus)?.focus();
}

async function previewExecution() {
  if (executions.composeAction || executions.preview || !executions.task.trim()) return;
  executions.error = "";
  executions.feedback = "";
  if (taskEncoder.encode(executions.task).length > taskMaxBytes || executions.task.includes("\0")) {
    executions.error = "Informe uma tarefa de até 64 KiB em UTF-8, sem caracteres NUL.";
    syncExecutionCompose("execution-task");
    return;
  }
  executions.composeAction = "preview";
  syncExecutionCompose();
  try {
    const payload = { papel: executions.role };
    if (executions.candidate) payload.candidato_id = executions.candidate;
    executions.preview = await api("/api/execucoes/previa", "POST", payload);
  } catch (error) {
    executions.error = error.message;
  } finally {
    executions.composeAction = "";
    syncExecutionCompose(executions.preview ? "execution-review-title" : "execution-preview");
  }
}

async function startExecution() {
  if (executions.composeAction || !executions.preview) return;
  executions.composeAction = "start";
  executions.error = "";
  syncExecutionCompose();
  let started = false;
  try {
    const { execucao } = await api("/api/execucoes", "POST", {
      confirmacao: executions.preview.confirmacao,
      tarefa: executions.task,
    });
    if (!execucao?.id) throw new Error("O painel não retornou a execução.");
    executions.preview = null;
    executions.retryStart = false;
    executions.feedback = "Execução registrada no histórico. O texto da tarefa continua no formulário.";
    recordExecution(execucao);
    selectExecution(execucao.id, execucao);
    started = true;
  } catch (error) {
    executions.retryStart = !error.status || error.status >= 500;
    executions.error = executions.retryStart
      ? `${error.message} Repita a confirmação para recuperar a mesma execução.`
      : error.message;
    if (!executions.retryStart) executions.preview = null;
  } finally {
    executions.composeAction = "";
    if (state.view === "executions") syncExecutionProfile();
    syncExecutionCompose(started ? "execution-detail-title" : executions.preview ? "execution-start" : "execution-preview");
    loadExecutionHistory();
  }
}

function executionTime(timestamp) {
  const parsed = new Date(timestamp);
  return timestamp && Number.isFinite(parsed.getTime()) ? localTimestamp.format(parsed) : "—";
}

function executionStatus(run) {
  const style = run.estado === "concluida" ? "chip-ok"
    : run.estado === "falhou" ? "execution-failed"
      : activeExecutionStates.has(run.estado) ? "execution-active" : "";
  return `<span class="chip ${style}">${escape(executionStates[run.estado] ?? run.estado)}</span>`;
}

function executionHistoryItems() {
  const latest = executions.items ?? [];
  const seen = new Set(latest.map((run) => run.id));
  return [...latest, ...executions.older.filter((run) => !seen.has(run.id))];
}

function renderExecutionHistory() {
  if (state.view !== "executions") return;
  const container = byId("execution-history");
  const items = executionHistoryItems();
  const cursor = executions.olderCursor === undefined ? executions.latestCursor : executions.olderCursor;
  let markup = executions.items === null
    ? '<p class="summary-text">Carregando histórico…</p>'
    : '<p class="execution-empty">As tarefas enviadas aparecem aqui.</p>';
  if (executions.historyError && executions.items === null) markup = "";
  if (items.length) {
    markup = `<ul class="execution-list" aria-label="Tarefas enviadas">${items.map((run) => `
      <li><button class="execution-row" type="button" data-execution-id="${escape(run.id)}"
        aria-controls="execution-detail" ${run.id === executions.selected ? 'aria-current="true"' : ""}>
        <span><strong>${escape(run.papel)} · ${escape(run.candidato.modelo)}</strong>
          <small>${escape(cliName(run.candidato.cli))} · ${escape(executionTime(run.criada_em))}</small></span>
        ${executionStatus(run)}
      </button></li>`).join("")}</ul>`;
    if (cursor) markup += `<button class="button button-subtle execution-older" type="button" id="execution-older"
      ${executions.loadingOlder ? "disabled" : ""}>${executions.loadingOlder ? "Carregando…" : "Carregar anteriores"}</button>`;
  }
  setExecutionMessage("execution-history-error", executions.historyError);
  if (container.executionMarkup === markup) return;
  const focused = document.activeElement;
  const scrollTop = container.querySelector(".execution-list")?.scrollTop;
  container.innerHTML = markup;
  container.executionMarkup = markup;
  if (scrollTop) container.querySelector(".execution-list")?.scrollTo(0, scrollTop);
  if (focused?.dataset.executionId) {
    [...container.querySelectorAll("[data-execution-id]")]
      .find((button) => button.dataset.executionId === focused.dataset.executionId)?.focus({ preventScroll: true });
  } else if (focused?.id === "execution-older") {
    (byId("execution-older") ?? byId("execution-refresh")).focus({ preventScroll: true });
  }
}

function renderExecutionDetail(focus = false) {
  if (state.view !== "executions") return;
  const container = byId("execution-detail");
  const run = executions.detail;
  let markup = "";
  if (run) {
    const metrics = [];
    if (Number.isFinite(run.duracao_ms)) metrics.push(["Duração", `${percent.format(run.duracao_ms / 1000)} s`]);
    if (Number.isFinite(run.tokens_entrada)) metrics.push(["Tokens de entrada", wholeNumber.format(run.tokens_entrada)]);
    if (Number.isFinite(run.tokens_entrada_cache)) metrics.push(["Tokens de entrada em cache", wholeNumber.format(run.tokens_entrada_cache)]);
    if (Number.isFinite(run.tokens_saida)) metrics.push(["Tokens de saída", wholeNumber.format(run.tokens_saida)]);
    if (Number.isFinite(run.custo_usd)) metrics.push(["Custo informado", usd.format(run.custo_usd)]);
    const cancelling = executions.cancelling === run.id;
    markup = `
      <div class="card-heading execution-detail-heading">
        <h3 id="execution-detail-title" tabindex="-1">Execução de ${escape(run.papel)}</h3>
        <span role="status">${executionStatus(run)}</span>
      </div>
      ${executionMetadata([
        ["CLI", cliName(run.candidato.cli)], ["Modelo", run.candidato.modelo],
        ["Esforço", run.candidato.esforco], ["Enviada em", executionTime(run.criada_em)],
        ...metrics,
      ])}
      ${cancellableExecutionStates.has(run.estado) ? `<div class="execution-actions">
        <button class="button button-danger" type="button" id="execution-cancel"${executions.cancelling ? " disabled" : ""}>
          ${cancelling ? "Solicitando…" : "Cancelar execução"}
        </button></div>` : ""}
      ${run.erro ? `<p class="notice notice-error execution-feedback">${escape(run.erro)}</p>` : ""}
      ${typeof run.resultado === "string" ? `<h4>Resultado</h4><pre class="execution-output"><code>${escape(run.resultado)}</code></pre>` : ""}
      ${run.estado === "concluida" ? renderExecutionEvaluation(run) : ""}`;
  } else if (executions.selected && !executions.detailError) {
    markup = '<p class="summary-text execution-feedback" role="status">Carregando execução…</p>';
  }
  const error = executions.cancelError || executions.detailError;
  if (error) markup += `<p class="notice notice-error execution-feedback" role="alert">${escape(error)}</p>`;
  if (container.executionMarkup !== markup) {
    const focused = document.activeElement;
    container.innerHTML = markup;
    container.executionMarkup = markup;
    if (focused?.id && !focused.isConnected) {
      (byId(focused.id) ?? byId("execution-detail-title"))?.focus({ preventScroll: true });
    }
  }
  if (focus) byId("execution-detail-title")?.focus();
}

function renderExecutionEvaluation(run) {
  const saving = executions.evaluating === run.id;
  const unavailable = Boolean(executions.evaluating);
  const label = saving ? "Salvando avaliação…"
    : run.avaliacao === true ? "Resultado aprovado."
      : run.avaliacao === false ? "Resultado reprovado." : "Sem avaliação.";
  return `
    <section class="execution-evaluation" aria-labelledby="execution-evaluation-title">
      <h4 id="execution-evaluation-title">Avaliação do resultado</h4>
      <p class="summary-text" role="status">${label}</p>
      <div class="execution-actions">
        <button class="button button-subtle" type="button" id="execution-reject"
          aria-pressed="${run.avaliacao === false}" aria-disabled="${unavailable}">Reprovar</button>
        <button class="button" type="button" id="execution-approve"
          aria-pressed="${run.avaliacao === true}" aria-disabled="${unavailable}">Aprovar</button>
      </div>
      ${executions.evaluationError ? `<p class="notice notice-error execution-feedback" role="alert">${escape(executions.evaluationError)}</p>` : ""}
    </section>`;
}

async function evaluateExecution(approved) {
  const run = executions.detail;
  if (executions.evaluating || run?.estado !== "concluida") return;
  executions.evaluating = run.id;
  executions.evaluationError = "";
  renderExecutionDetail();
  try {
    const saved = await api(`/api/execucoes/${encodeURIComponent(run.id)}/avaliar`, "POST", { aprovada: approved });
    if (executions.detail?.id === run.id) {
      executions.detailRequest = null;
      executions.detail.avaliacao = saved.aprovada;
    }
    loadMetrics();
  } catch (error) {
    if (executions.selected === run.id) executions.evaluationError = error.message;
  } finally {
    executions.evaluating = "";
    renderExecutionDetail();
  }
}

function scheduleExecutionPoll() {
  clearTimeout(executions.historyTimer);
  if (state.view !== "executions" || document.hidden) return;
  const active = executions.items?.some((run) => activeExecutionStates.has(run.estado))
    || activeExecutionStates.has(executions.detail?.estado);
  const delay = executions.historyError ? 10000 : active ? 2500 : 5000;
  executions.historyTimer = setTimeout(loadExecutionHistory, delay);
}

async function loadExecutionHistory() {
  if (state.view !== "executions" || document.hidden || executions.historyRequest) return;
  clearTimeout(executions.historyTimer);
  const version = executions.historyVersion;
  const request = api("/api/execucoes");
  executions.historyRequest = request;
  try {
    const data = await request;
    if (version !== executions.historyVersion) return;
    if (executions.olderCursor !== undefined) {
      const knownIds = new Set([...data.execucoes, ...executions.older].map((run) => run.id));
      const displaced = executions.items?.filter((run) => !knownIds.has(run.id)) ?? [];
      executions.older.unshift(...displaced);
    }
    executions.items = data.execucoes;
    executions.latestCursor = data.anterior;
    executions.historyError = "";
    const current = data.execucoes.find((run) => run.id === executions.selected);
    const previous = executions.detail;
    if (state.view === "executions" && executions.selected && (
      !previous || executions.detailError || (current && current.estado !== previous.estado)
      || (!current && activeExecutionStates.has(previous.estado))
    )) loadExecutionDetails(executions.selected);
  } catch (error) {
    executions.historyError = error.message;
  } finally {
    executions.historyRequest = null;
    renderExecutionHistory();
    if (version !== executions.historyVersion) loadExecutionHistory();
    else scheduleExecutionPoll();
  }
}

async function loadOlderExecutions() {
  const cursor = executions.olderCursor === undefined ? executions.latestCursor : executions.olderCursor;
  if (!cursor || executions.loadingOlder) return;
  executions.loadingOlder = true;
  executions.olderCursor = cursor;
  renderExecutionHistory();
  try {
    const data = await api(`/api/execucoes?antes=${encodeURIComponent(cursor)}`);
    const existing = new Set(executions.older.map((run) => run.id));
    executions.older.push(...data.execucoes.filter((run) => !existing.has(run.id)));
    executions.olderCursor = data.anterior;
    executions.historyError = "";
  } catch (error) {
    executions.historyError = error.message;
  } finally {
    executions.loadingOlder = false;
    renderExecutionHistory();
    scheduleExecutionPoll();
  }
}

function recordExecution(run) {
  executions.historyVersion++;
  const index = executions.items?.findIndex((item) => item.id === run.id) ?? -1;
  const oldIndex = executions.older.findIndex((item) => item.id === run.id);
  if (index >= 0) executions.items[index] = run;
  else if (oldIndex >= 0) executions.older[oldIndex] = run;
  else executions.items = [run, ...(executions.items ?? [])];
  renderExecutionHistory();
}

function selectExecution(id, result = null) {
  if (executions.selected !== id || result) {
    executions.selected = id;
    executions.detail = result;
    executions.detailError = "";
    executions.cancelError = "";
    executions.evaluationError = "";
    executions.detailRequest = null;
    renderExecutionHistory();
    renderExecutionDetail();
  }
  if (!result) loadExecutionDetails(id, true);
}

async function loadExecutionDetails(id, focus = false) {
  if (executions.detailRequest?.id === id) return;
  const request = { id };
  executions.detailRequest = request;
  try {
    const { execucao, avaliacao } = await api(`/api/execucoes/${encodeURIComponent(id)}`);
    if (executions.detailRequest !== request) return;
    executions.detail = { ...execucao, avaliacao };
    executions.detailError = "";
    const olderIndex = executions.older.findIndex((run) => run.id === id);
    if (olderIndex >= 0) {
      executions.older[olderIndex] = execucao;
      renderExecutionHistory();
    }
  } catch (error) {
    if (executions.detailRequest !== request) return;
    executions.detailError = error.message;
  } finally {
    if (executions.detailRequest === request) {
      executions.detailRequest = null;
      renderExecutionDetail(focus);
    }
  }
}

async function cancelExecution() {
  const run = executions.detail;
  if (executions.cancelling || !cancellableExecutionStates.has(run?.estado)) return;
  executions.cancelling = run.id;
  executions.cancelError = "";
  renderExecutionDetail();
  try {
    const { execucao } = await api(`/api/execucoes/${encodeURIComponent(run.id)}/cancelar`, "POST", {});
    recordExecution(execucao);
    if (executions.selected === run.id) selectExecution(run.id, execucao);
  } catch (error) {
    if (executions.selected === run.id) executions.cancelError = error.message;
  } finally {
    executions.cancelling = "";
    renderExecutionDetail();
    loadExecutionHistory();
  }
}

async function run(action, callback, showError = (error) => messages("", error)) {
  if (state.busy !== null) return;
  state.busy = action;
  messages();
  syncActions();
  try {
    await callback();
  } catch (error) {
    showError(error.message);
  } finally {
    state.busy = null;
    syncActions();
  }
}

function invalidatePreview() {
  if (state.preview) {
    state.preview = null;
    renderPreview();
  }
}

function validateNumbers() {
  for (const [key, label] of Object.entries(limitLabels)) {
    const value = key.startsWith("orcamento_") && !(key in state.draft.limites) ? 0 : state.draft.limites[key];
    const minimum = key.startsWith("orcamento_") || key === "reserva_prazo_segundos" ? 0 : 1;
    const maximum = key.startsWith("orcamento_") ? 1000000000 : 1000000;
    if (!Number.isInteger(value) || value < minimum || value > maximum) {
      throw new Error(`${label}: informe um inteiro entre ${minimum} e ${maximum.toLocaleString("pt-BR")}.`);
    }
  }
  for (const [role, config] of Object.entries(state.draft.papeis)) {
    for (const candidate of config.candidatos) {
      const prefix = `${role}, ${candidateName(candidate)}`;
      if (!Number.isFinite(candidate.peso) || candidate.peso < 0 || candidate.peso > 100) {
        throw new Error(`${prefix}: informe um peso entre 0 e 100%.`);
      }
      if (!Number.isInteger(candidate.prioridade) || candidate.prioridade < 0 || candidate.prioridade > 4294967295) {
        throw new Error(`${prefix}: informe uma prioridade inteira entre 0 e 4.294.967.295.`);
      }
      if (candidate.custo_relativo !== null && (!Number.isFinite(candidate.custo_relativo) || candidate.custo_relativo < 0)) {
        throw new Error(`${prefix}: informe um custo relativo não negativo ou deixe o campo em branco.`);
      }
    }
  }
}
function editCandidate(target) {
  const details = target.closest("[data-candidate]");
  if (!details) return;
  const candidate = roleConfig().candidatos.find((item) => item.id === details.dataset.candidate);
  const key = target.dataset.candidateField;
  if (key === "cli") {
    candidate.cli = target.value;
    candidate.modelo = "";
    candidate.esforco = "";
    state.manualModels.delete(candidateKey(candidate.id));
  } else if (key === "modelo") {
    const manual = target.value === manualChoice;
    if (manual) state.manualModels.add(candidateKey(candidate.id));
    else state.manualModels.delete(candidateKey(candidate.id));
    candidate.modelo = manual ? "" : target.value;
    candidate.esforco = "";
  } else if (key === "esforco") {
    candidate.esforco = target.value;
  }
  state.expanded.add(candidateKey(candidate.id));
  invalidatePreview();
  render(key === "modelo" && target.value === manualChoice ? `${target.id}-manual` : target.id);
}

function addCandidate() {
  const candidates = roleConfig().candidatos;
  let sequence = 1;
  while (candidates.some((candidate) => candidate.id === `candidato-${sequence}`)) sequence++;
  const id = `candidato-${sequence}`;
  const priority = Math.min(4294967295, Math.max(0, ...candidates.map((candidate) => candidate.prioridade ?? 0)) + 1);
  candidates.push({
    id, cli: "", modelo: "", esforco: "", peso: candidates.length ? 0 : 100,
    prioridade: priority, custo_relativo: null,
  });
  state.expanded.add(candidateKey(id));
  invalidatePreview();
  render(`candidate-${candidates.length - 1}-cli`);
}

function removeCandidate(details) {
  const id = details.dataset.candidate;
  const config = roleConfig();
  config.candidatos = config.candidatos.filter((candidate) => candidate.id !== id);
  if (config.fixado === id) config.fixado = null;
  state.expanded.delete(candidateKey(id));
  state.manualModels.delete(candidateKey(id));
  invalidatePreview();
  render("add-candidate");
}

function openApply() {
  if (state.busy !== null) return;
  try {
    validateNumbers();
  } catch (error) {
    messages("", error.message);
    return;
  }
  byId("apply-error").hidden = true;
  const warning = byId("apply-warning");
  warning.hidden = snapshot() === state.saved;
  warning.textContent = "A aplicação usa a configuração em edição. Para guardá-la como perfil, use Salvar perfil.";
  const roles = state.roles.filter((role) => state.draft.papeis[role]?.ativo);
  applyFields.innerHTML = roles.map((role, index) => {
    const config = state.draft.papeis[role];
    const candidates = config.fixado
      ? config.candidatos.filter((candidate) => candidate.id === config.fixado)
      : config.candidatos;
    const selected = candidates.length === 1 ? candidates[0].id : "";
    const options = option("", "Selecione um candidato", selected) + candidates.map((candidate) =>
      option(candidate.id, `${candidateName(candidate)} (${candidate.id})`, selected)).join("");
    return `<div class="field">
      <label for="apply-role-${index}">${escape(role)}${config.fixado ? " · fixado" : ""}</label>
      <select required id="apply-role-${index}" name="${escape(role)}">${options}</select>
      ${candidates.length ? "" : "<small>Ative o papel somente depois de adicionar um candidato.</small>"}
    </div>`;
  }).join("") || '<p class="summary-text">Nenhum papel ativo. Serão gravados os limites e a configuração de QA2.</p>';
  dialog.showModal();
}

byId("navigation").addEventListener("click", (event) => {
  const button = event.target.closest("button");
  if (!button) return;
  const previousView = state.view;
  if (button.dataset.view) state.view = button.dataset.view;
  if (button.dataset.role) state.role = button.dataset.role;
  messages();
  render("screen-title");
  if (state.view === "executions" && previousView !== "executions") loadExecutionHistory();
  if (state.view === "metrics" && previousView !== "metrics") loadMetrics();
  if (state.view === "quality" && previousView !== "quality") {
    loadQualityDeliveries();
    if (quality.history === null) loadQualityHistory();
  }
});

screen.addEventListener("toggle", (event) => {
  const details = event.target;
  if (!details.matches("[data-candidate]") || !details.isConnected) return;
  const key = candidateKey(details.dataset.candidate);
  if (details.open) state.expanded.add(key);
  else state.expanded.delete(key);
}, true);

screen.addEventListener("input", (event) => {
  const target = event.target;
  if (target.form?.id === "quality-form" && target.name) {
    quality.draft[target.name] = target.value;
    if (target.id === "quality-tarefa") target.setCustomValidity("");
    return;
  }
  if (target.id === "execution-task") {
    executions.task = target.value;
    executions.preview = null;
    executions.error = "";
    executions.feedback = "";
    syncExecutionCompose();
    return;
  }
  const details = target.closest("[data-candidate]");
  if (target.dataset.number) {
    const key = target.dataset.number;
    const value = target.value === "" || !Number.isFinite(target.valueAsNumber) ? null : target.valueAsNumber;
    if (details) {
      const candidate = roleConfig().candidatos.find((item) => item.id === details.dataset.candidate);
      candidate[key] = value;
      if (key === "peso") {
        details.querySelector("[data-candidate-weight]").textContent = value === null ? "—" : `${percent.format(value)}%`;
        renderWeightSummary();
      }
    } else {
      state.draft.limites[key] = value;
    }
  } else if (target.dataset.manual && details) {
    const candidate = roleConfig().candidatos.find((item) => item.id === details.dataset.candidate);
    candidate[target.dataset.manual] = target.value;
    if (target.dataset.manual === "modelo") {
      candidate.esforco = "";
      const model = modelFor(candidate);
      const base = target.id.replace(/-modelo-manual$/, "");
      details.querySelector("[data-effort]").innerHTML = renderEffortControl(candidate, base, model);
    }
    syncCandidateSummary(details, candidate);
  } else {
    return;
  }
  invalidatePreview();
  renderRolePresets();
  syncActions();
});

screen.addEventListener("change", (event) => {
  const target = event.target;
  if (target.id === "quality-task-filter") {
    quality.task = target.value;
    renderQualityResults();
    return;
  }
  if (target.hasAttribute("data-quality-execution")) {
    if (target.checked) quality.selected.add(target.value);
    else quality.selected.delete(target.value);
    renderQualitySelection();
    return;
  }
  if (target.id === "execution-role" || target.id === "execution-candidate") {
    if (target.id === "execution-role") {
      executions.role = target.value;
      executions.candidate = "";
    } else {
      executions.candidate = target.value;
    }
    executions.preview = null;
    executions.error = "";
    executions.feedback = "";
    syncExecutionProfile();
    syncExecutionCompose();
    return;
  }
  if (target.dataset.config) {
    const key = target.dataset.config;
    roleConfig()[key] = key === "ativo" ? target.checked : (target.value || null);
    invalidatePreview();
    render(target.id);
  }
  if (target.dataset.candidateField) editCandidate(target);
});

screen.addEventListener("submit", (event) => {
  if (event.target.id === "quality-form") {
    event.preventDefault();
    saveQualityDelivery(event.target);
    return;
  }
  if (event.target.id !== "execution-form") return;
  event.preventDefault();
  previewExecution();
});

screen.addEventListener("click", (event) => {
  const control = event.target.closest("button");
  if (control?.dataset.qualityMode) {
    openQualityEditor(control.dataset.qualityMode);
    return;
  }
  if (control?.dataset.qualityRemove) {
    const id = control.dataset.qualityRemove;
    quality.selected.delete(id);
    const checkbox = [...byId("quality-history-list").querySelectorAll("input")].find((input) => input.value === id);
    if (checkbox) checkbox.checked = false;
    renderQualitySelection();
    (byId("quality-selected").querySelector("button") ?? byId("quality-history-title")).focus();
    return;
  }
  if (control?.dataset.rolePreset) {
    applyRolePreset(control.dataset.rolePreset);
    return;
  }
  if (control?.id === "undo-role-preset") {
    undoRolePreset();
    return;
  }
  if (control?.dataset.executionId) {
    selectExecution(control.dataset.executionId);
    return;
  }
  switch (control?.id) {
    case "execution-start":
      startExecution();
      return;
    case "execution-discard":
      executions.preview = null;
      executions.error = "";
      syncExecutionCompose("execution-task");
      return;
    case "execution-refresh":
      loadExecutionHistory();
      return;
    case "execution-older":
      loadOlderExecutions();
      return;
    case "execution-cancel":
      cancelExecution();
      return;
    case "execution-reject":
    case "execution-approve":
      evaluateExecution(control.id === "execution-approve");
      return;
    case "metrics-refresh":
      loadMetrics();
      return;
    case "quality-new":
      openQualityEditor();
      return;
    case "quality-history-refresh":
      loadQualityHistory();
      return;
    case "quality-history-older":
      if (quality.cursor) loadQualityHistory(quality.cursor);
      return;
  }
  const button = event.target.closest("[data-action]");
  if (!button) return;
  switch (button.dataset.action) {
    case "add":
      addCandidate();
      break;
    case "remove":
      removeCandidate(button.closest("[data-candidate]"));
      break;
    case "refresh":
      run("refresh", async () => {
        const result = await api("/api/catalogo/atualizar", "POST", {});
        state.catalog = result.catalogo;
        invalidatePreview();
        render(document.activeElement === button ? button.id : undefined);
        messages("Catálogo atualizado.");
      });
      break;
    case "preview":
      run("preview", async () => {
        validateNumbers();
        const role = state.role;
        const draft = snapshot();
        const result = await api("/api/previa", "POST", { perfil: JSON.parse(draft), papel: role });
        if (snapshot() === draft) {
          state.preview = { role, data: result };
          renderPreview();
        }
      });
      break;
  }
});

document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    clearTimeout(executions.historyTimer);
    clearTimeout(projectMetrics.timer);
    clearTimeout(quality.timer);
  } else {
    loadExecutionHistory();
    loadMetrics();
    loadQualityDeliveries();
  }
});

byId("retry").addEventListener("click", bootstrap);
byId("save").addEventListener("click", () => {
  run("save", async () => {
    validateNumbers();
    const draft = snapshot();
    const result = await api("/api/perfil", "PUT", { perfil: JSON.parse(draft) });
    state.saved = JSON.stringify(result.perfil);
    if (snapshot() === draft) {
      state.draft = result.perfil;
      state.presetUndo = null;
    }
    if (state.view === "roles") renderRolePresets();
    if (state.view === "executions") {
      syncExecutionProfile();
      syncExecutionCompose();
    }
    messages("Perfil salvo.");
  });
});
byId("apply").addEventListener("click", openApply);
byId("close-apply").addEventListener("click", () => dialog.close());
byId("cancel-apply").addEventListener("click", () => dialog.close());
dialog.addEventListener("cancel", (event) => {
  if (state.busy === "apply") event.preventDefault();
});
byId("apply-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const error = byId("apply-error");
  error.hidden = true;
  const fields = new FormData(event.target);
  run("apply", async () => {
    const result = await api("/api/aplicar", "POST", { perfil: state.draft, escolhas: Object.fromEntries(fields) });
    dialog.close();
    const backup = result.backup ? ` Cópia anterior: ${result.backup}.` : "";
    const warnings = result.avisos?.length ? ` ${result.avisos.join(" ")}` : "";
    const outcome = result.alterado === false ? "Configuração já aplicada em" : "Aplicado em";
    messages(`${outcome} ${result.arquivo}.${backup}${warnings}`);
  }, (message) => {
    error.textContent = message;
    error.hidden = false;
  });
});

bootstrap();
