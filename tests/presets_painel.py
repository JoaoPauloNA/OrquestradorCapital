"""Exercita os arranjos no Brave isolado. Execute com python3 tests/presets_painel.py."""

import json
import os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import shutil
import subprocess
from tempfile import TemporaryDirectory
from threading import Event, Thread
from urllib.parse import urlparse


WEB = Path(__file__).resolve().parents[1] / "web"
CSP = (
    "default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; "
    "img-src 'self' data:; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
)


def candidate(identifier, cli, model, weight=100, effort="high"):
    return dict(id=identifier, cli=cli, modelo=model, esforco=effort, peso=weight,
                prioridade=2, custo_relativo=0.25)


def role(*candidates, active=True):
    return dict(ativo=active, estrategia="ponderada", fixado=None, candidatos=candidates)


INITIAL = {
    "papeis": {
        "CP": role(candidate("personalizado", "codex", "cp-personalizado", 25),
                   candidate("alternativa", "agy", "outro", 75)),
        "LE": role(candidate("legado", "agy", "le-personalizado")),
        "SA": role(active=False),
        "QA1": role(active=False),
        "QA2": role(candidate("qa2", "claude", "sonnet")),
    },
    "limites": dict(delegados_simultaneos=3, rodadas_qa1=5, correcoes_le=3,
                    analises_qa2=3, reserva_prazo_segundos=3600),
}
CATALOG = {"clis": [
    dict(id="codex", disponivel=True, modelos_confirmados=True,
         modelos=[dict(id="cp-personalizado", estado="listado"),
                  dict(id="gpt-6.3-astra", estado="listado")]),
    dict(id="claude", disponivel=True, modelos_confirmados=True,
         modelos=[dict(id="claude-padrao", estado="listado", padrao=True),
                  dict(id="sonnet", estado="listado", esforcos=["medium"])]),
]}

BROWSER_TEST = r"""
const $ = (id) => document.getElementById(id);
const preset = (name) => $(`preset-${name}`);
const selected = (name) => preset(name).getAttribute('aria-pressed') === 'true';
const current = () => fetch('/verificar').then((response) => response.json());
const check = (condition, message) => { if (!condition) throw new Error(message); };
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(condition, message) {
  for (let i = 0; i < 100; i++) {
    if (await condition()) return;
    await delay(40);
  }
  throw new Error(message);
}
function assertCandidate(profile, role, cli, model, effort = 'medium') {
  const config = profile.papeis[role];
  const chosen = config.candidatos.find((candidate) => candidate.id === config.fixado);
  check(config.ativo && chosen?.cli === cli && chosen.modelo === model &&
    chosen.esforco === effort && chosen.peso === 100, `candidato de ${role}`);
}
const report = (error) => fetch('/resultado', {method:'POST', body: JSON.stringify({error})});
(async () => {
  await until(() => preset('codex'), 'carregar Papéis');
  check(document.documentElement.scrollWidth <= innerWidth, 'papéis cabem na janela estreita');
  const initial = await current();
  if (location.search === '?claude') {
    check(selected('claude') && initial.saves === 2, 'recarregar preserva arranjo Claude');
    assertCandidate(initial.profile, 'CP', 'claude', 'claude-padrao');
    assertCandidate(initial.profile, 'LE', 'codex', 'gpt-6.2-sol');
    assertCandidate(initial.profile, 'SA', 'codex', 'gpt-6.2-sol');
    assertCandidate(initial.profile, 'QA1', 'claude', 'sonnet');
    check(initial.profile.papeis.CP.candidatos.length === 3, 'CP anterior e alternativa continuam no perfil');
    check(initial.profile.papeis.LE.candidatos.length === 3, 'LE anterior continua no perfil');
    check(initial.profile.papeis.QA2.candidatos[0].id === 'qa2' &&
      initial.profile.limites.delegados_simultaneos === 3, 'outros papéis e limites preservados');
    document.querySelector('[data-view="limits"]').click();
    const tokens = $('limit-orcamento_tokens');
    check(tokens && tokens.value === '0', 'sem limite em perfis antigos');
    tokens.value = '5000';
    tokens.dispatchEvent(new Event('input',{bubbles:true}));
    $('save').click();
    await until(() => $('save').disabled && $('notice').textContent === 'Perfil salvo.', 'salvar orçamento');
    check((await current()).profile.limites.orcamento_tokens === 5000,'orçamento persistido');
    document.querySelector('[data-view="metrics"]').click();
    await until(() => document.querySelector('.metrics-table'), 'tabela de desempenho');
    check($('metrics-content').textContent.includes('modelo-exemplo'), 'nome do modelo exibido');
    check($('metrics-content').textContent.includes('Sem dados'), 'custo ausente indicado');
    check(document.documentElement.scrollWidth <= innerWidth, 'métricas cabem na janela estreita');
    document.querySelector('[data-view="quality"]').click();
    await until(() => document.querySelector('.quality-table'), 'comparativo de qualidade');
    check($('quality-results').textContent.includes('Sem dados'), 'tempo ausente preservado');
    check(document.querySelector('.quality-deltas').textContent.includes('+300'), 'cálculo da diferença');
    check(document.documentElement.scrollWidth <= innerWidth, 'comparação cabe na janela estreita');
    await report('');
    return;
  }
  if (location.search === '?codex') {
    check(selected('codex') && initial.saves === 1, 'recarregar preserva arranjo Codex');
    assertCandidate(initial.profile, 'CP', 'codex', 'cp-personalizado', 'high');
    assertCandidate(initial.profile, 'LE', 'claude', 'sonnet');
    assertCandidate(initial.profile, 'SA', 'claude', 'sonnet');
    assertCandidate(initial.profile, 'QA1', 'codex', 'gpt-6.2-sol');
    check(initial.profile.papeis.CP.candidatos[1].peso === 75, 'peso das alternativas preservado');
    preset('claude').click();
    check(selected('claude') && preset('claude').closest('article').textContent.includes('Fora do catálogo'),
      'indisponibilidade sinalizada sem substituir modelo');
    $('undo-role-preset').click();
    check(selected('codex'), 'desfazer restaura o arranjo anterior');
    preset('claude').click();
    check((await current()).saves === 1, 'trocar e desfazer operam no rascunho');
    $('save').click();
    await until(() => $('save').disabled && $('notice').textContent === 'Perfil salvo.', 'salvar arranjo Claude');
    location.search = '?claude';
    return;
  }
  check(!selected('codex') && !selected('claude') && initial.saves === 0, 'perfil customizado inicia sem arranjo');
  check(preset('codex').closest('article').textContent.includes('cp-personalizado'), 'prévia mantém CP inequívoco');
  preset('codex').click();
  check(selected('codex') && !$('save').disabled, 'troca marca o rascunho');
  check((await current()).saves === 0, 'arranjo não salva por conta própria');
  $('apply').click();
  check($('apply-dialog').open && $('apply-fields').textContent.includes('cp-personalizado') &&
    $('apply-fields').textContent.includes('gpt-6.2-sol'), 'aplicação reutiliza o rascunho');
  $('cancel-apply').click();
  $('save').click();
  await until(() => $('save').disabled && $('notice').textContent === 'Perfil salvo.', 'salvar arranjo Codex');
  location.search = '?codex';
})().catch((error) => report(error.stack));
"""


def test(browser, temp):
    profile = temp / "perfil.json"
    profile.write_text(json.dumps(INITIAL), encoding="utf-8")
    done = Event()
    report = []
    saves = 0

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *_args):
            pass

        def reply(self, body, content_type="application/json"):
            if content_type == "application/json":
                body = json.dumps(body)
            payload = body.encode()
            self.send_response(200)
            self.send_header("Content-Type", content_type + "; charset=utf-8")
            self.send_header("Content-Security-Policy", CSP)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)

        def json_body(self):
            return json.loads(self.rfile.read(int(self.headers["Content-Length"])))

        def do_GET(self):
            route = urlparse(self.path).path
            saved = json.loads(profile.read_text(encoding="utf-8"))
            if route == "/":
                page = (WEB / "index.html").read_text(encoding="utf-8")
                self.reply(page.replace("</head>", '<script defer src="/test.js"></script></head>'), "text/html")
            elif route in ("/app.js", "/app.css"):
                types = {"/app.js": "text/javascript", "/app.css": "text/css"}
                self.reply((WEB / route[1:]).read_text(encoding="utf-8"), types[route])
            elif route == "/test.js":
                self.reply(BROWSER_TEST, "text/javascript")
            elif route == "/api/painel":
                self.reply(dict(papeis=list(INITIAL["papeis"]), perfil=saved, catalogo=CATALOG,
                                csrf="token-fixture", projeto="/projetos/teste"))
            elif route == "/api/qualidade":
                values = dict(tarefa="Painel", funcional=10, usabilidade=8, estetica=8.5, aceita=True,
                              minutos_usuario=None, intervencoes_usuario=0, rodadas_agente=1,
                              qualidade=8.83333, execucoes=[], observacoes="Revisão visual")
                self.reply(dict(entregas=[dict(values, modo="direto", tokens=1000),
                                          dict(values, modo="orquestrado", tokens=1300)]))
            elif route == "/api/execucoes":
                self.reply(dict(execucoes=[], anterior=None))
            elif route == "/api/metricas":
                item = dict(valor=15, sem_dado=0)
                total = dict(execucoes=1, sucessos=1, falhas=0, canceladas=0, interrompidas=0, ativas=0,
                             avaliacoes=dict(aprovadas=1, reprovadas=0, sem_avaliacao=0),
                             tempo_medio_ms=item, tokens_entrada=item, tokens_saida=item,
                             tokens_entrada_cache=item, custo_usd=dict(valor=None, sem_dado=1))
                self.reply(dict(totais=total, grupos=[dict(total, cli="codex", modelo="modelo-exemplo", papel="LE")]))
            elif route == "/verificar":
                self.reply(dict(profile=saved, saves=saves))
            else:
                self.send_error(404)

        def do_PUT(self):
            nonlocal saves
            if self.path != "/api/perfil" or self.headers.get("X-CSRF-Token") != "token-fixture":
                self.send_error(403)
                return
            payload = self.json_body()
            profile.write_text(json.dumps(payload["perfil"]), encoding="utf-8")
            saves += 1
            self.reply(payload)

        def do_POST(self):
            if self.path == "/resultado":
                report.append(self.json_body()["error"])
            else:
                report.append(f"Mutação inesperada no fixture: {self.path}")
            self.reply({})
            done.set()

    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        browser_log = temp / "brave.log"
        with browser_log.open("w+") as log:
            process = subprocess.Popen([
                browser, "--headless", "--no-first-run", "--disable-background-networking",
                "--disable-extensions", "--disable-component-update", "--disable-sync",
                "--no-proxy-server", "--window-size=500,900", f"--user-data-dir={temp / 'brave'}",
                f"http://127.0.0.1:{server.server_port}/",
            ], stdin=subprocess.DEVNULL, stdout=log, stderr=log)
            try:
                if not done.wait(25):
                    log.seek(0)
                    raise AssertionError(f"O Brave não concluiu o teste.\n{log.read()[-2500:]}")
                if report[0]:
                    raise AssertionError(report[0])
            finally:
                process.terminate()
                try:
                    process.wait(3)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
                server.shutdown()


if __name__ == "__main__":
    brave = os.environ.get("BRAVE_BINARY") or shutil.which("brave-browser") or shutil.which("brave")
    mac_brave = Path("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser")
    if not brave and mac_brave.is_file():
        brave = str(mac_brave)
    if not brave:
        raise SystemExit("Defina BRAVE_BINARY com o caminho do Brave.")
    with TemporaryDirectory(prefix="orquestrador-presets-") as directory:
        test(brave, Path(directory))
    print("Os dois arranjos passaram no Brave isolado.")
