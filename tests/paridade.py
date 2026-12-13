"""Compare as validações MCP do JAR 0.3.0 com o binário Rust de release."""

import argparse
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import sys
import tempfile
import threading

REPOSITORY = Path(__file__).resolve().parents[1]
BRIEF = """# Trabalho
| Papel | Quem |
## 1. Contexto
## 2. Objetivo e escopo
## 3. Requisitos e prioridades
| Id | Descrição |
| --- | --- |
| R1 | Fazer tarefa A |

| Revisor | Exigido |
| --- | --- |
| Crítico visual | Sim, frontend |
| Segurança | Sim |
## 4. Restrições e ambiente
Projeto Java 25.
**Escrita permitida**
| Caminho | Quem escreve | O quê |
| --- | --- | --- |
| DESTINO_DE_TESTE | SA | Testes |
## 5. Autonomia e lacunas
## 6. Execução e validação
## 7. Critérios de conclusão
ENTREGAR CORRIGIR PENDENTE
## 8. Entregáveis e evidências
"""
PROFILE = """[LE]
cli = 'agy'
modelo = 'agy1'
subagentes = false
[QA1]
cli = 'agy'
modelo = 'agy2'
[QA2]
ativo = true
cli = 'nope'
[REVISOR-VISUAL]
cli = 'agy'
modelo = 'agy1'
[SA]
modo = 'subagente-do-LE'
"""


def prepare_fixtures(directory):
    brief = BRIEF.replace("DESTINO_DE_TESTE", directory.as_posix())
    brief_invalid = (
        brief.replace("ENTREGAR CORRIGIR PENDENTE", "ENTREGAR CORRIGIR")
        .replace(directory.as_posix(), "./repo")
        .replace("Java 25", "Java 21")
    )
    qa = {
        "verdict": "concerns",
        "estado": "CORRIGIR",
        "criterios": {"z": None, "a": {"atendido": True}},
        "achados": [{"id": "A", "severidade": "P2", "onde": "página", "evidencia": "log"}],
        "versao_revisada": {"head": "abc", "manifesto_sha256": "def"},
    }
    correction = {
        "verdict": "pass",
        "estado": "ENTREGAR",
        "rodada": 2,
        "papel": "SA",
        "criterios": [{
            "id": "R1",
            "atendido": True,
            "evidencia": "ok",
            "evidencias": [{"tipo": "teste", "ref": "foo", "resultado": "ok"}],
        }],
        "devolucao": {"origem": "RELATORIO-QA1-3.json"},
        "respostas_aos_achados": [{"id": "A", "resposta": "corrigido", "evidencia": ["log"]}],
    }
    visual = {
        "verdict": "pass",
        "criterios": [{"evidencia": "App.TSX:15"}],
        "achados": [],
        "problemas": [{"gravidade": "P1", "captura": "imagem.png"}],
    }
    documents = {
        "BRIEF-CP-1.md": brief,
        "BRIEF-SA-1.md": brief.replace("# Trabalho", "# Trabalho\n\nBRIEF-CP-1.md"),
        "BRIEF-SA-2.md": brief.replace("# Trabalho", "# Trabalho\n\nBRIEF-CP-2.md"),
        "BRIEF-CP-2.md": brief_invalid,
        "BRIEF-CP-3.md": "# Devolução\nPedido original",
        "RELATORIO-QA1-3.json": json.dumps(qa),
        "RELATORIO-SA-3.json": json.dumps(correction),
        "RELATORIO-SA-4.json": json.dumps({
            **correction, "devolucao": {"origem": "RELATORIO-QA1-999.json"},
        }),
        "RELATORIO-SA-5.json": json.dumps({
            "verdict": "pass", "criterios": [{"evidencia": "ok"}],
        }),
        "RELATORIO-REV-VISUAL-3.json": json.dumps(visual),
        "RELATORIO-REV-VISUAL-4.json": (
            '{"verdict":"pass","problemas":[{"gravidade":"P1","gravidade":"P2"}]}'
        ),
    }
    for name, content in documents.items():
        (directory / name).write_text(content, encoding="utf-8")
    (directory / "papeis.toml").write_text(PROFILE, encoding="utf-8")
    (directory / "padrao.toml").write_text("[limites]\nrodadas_qa1 = 8\n", encoding="utf-8")

    # Isole a descoberta de CLIs para que ela não use instalações do usuário.
    binary_path = directory / "bin"
    binary_path.mkdir()
    if os.name == "posix":
        agy = binary_path / "agy"
        agy.write_bytes(b"#!/bin/sh\n[ \"$1\" = models ] || exit 1\nprintf 'agy1\\tprimeiro\\n'\n")
        agy.chmod(0o755)

    calls = [
        ("perfil_ler", {}),
        ("perfil_validar", {}),
        ("revisores_exigidos", {"arquivo": "BRIEF-CP-1.md"}),
    ]
    for name in documents:
        tool = "brief_validar" if name.startswith("BRIEF-") else "relatorio_validar"
        calls.append((tool, {"arquivo": name}))
    return calls, binary_path


def requests(calls):
    yield {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "paridade", "version": "1"},
        },
    }
    yield {"jsonrpc": "2.0", "method": "notifications/initialized"}
    for request_id, (tool, arguments) in enumerate(calls, start=2):
        yield {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "tools/call",
            "params": {"name": tool, "arguments": arguments},
        }


def run_server(command, calls, environment):
    responses = queue.Queue()
    with tempfile.TemporaryFile() as stderr, subprocess.Popen(
        command,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=stderr,
        encoding="utf-8",
        env=environment,
    ) as server:
        def read_responses():
            for line in server.stdout:
                responses.put(line)
            responses.put(None)

        reader = threading.Thread(target=read_responses, daemon=True)
        reader.start()
        try:
            results = []
            for request in requests(calls):
                server.stdin.write(json.dumps(request) + "\n")
                server.stdin.flush()
                if "id" not in request:
                    continue
                line = responses.get(timeout=75)
                if line is None:
                    raise RuntimeError("servidor encerrou antes de responder")
                reply = json.loads(line)
                if reply.get("id") != request["id"] or "result" not in reply:
                    raise RuntimeError(f"resposta JSON-RPC inesperada {reply}")
                if request["id"] != 1:
                    result = reply["result"]
                    results.append((result["isError"], json.loads(result["content"][0]["text"])))
            server.stdin.close()
            if server.wait(timeout=10) != 0:
                raise RuntimeError(f"servidor encerrou com código {server.returncode}")
            return results
        except (OSError, ValueError, KeyError, queue.Empty, subprocess.TimeoutExpired, RuntimeError) as error:
            if server.poll() is None:
                server.kill()
                server.wait()
            stderr.seek(0)
            diagnostic = stderr.read().decode("utf-8", errors="replace").strip()
            raise RuntimeError(f"{command[0]}: {error!r}\n{diagnostic}".rstrip()) from error
        finally:
            reader.join(timeout=1)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("jar", type=Path, help="JAR do orquestrador Java 0.3.0")
    options = parser.parse_args()
    java = shutil.which("java")
    if java is None:
        parser.error("java não encontrado no PATH. O JAR requer Java 25.")
    if not options.jar.is_file():
        parser.error(f"JAR não encontrado em {options.jar}")
    rust_name = "orquestrador.exe" if os.name == "nt" else "orquestrador"
    rust = REPOSITORY / "target" / "release" / rust_name
    if not rust.is_file():
        parser.error("binário Rust ausente. Execute cargo build --release.")

    with tempfile.TemporaryDirectory(prefix="orquestrador-paridade-") as temporary:
        directory = Path(temporary).resolve()
        calls, binary_path = prepare_fixtures(directory)
        environment = {**os.environ, "PATH": str(binary_path)}
        arguments = [
            "--pasta", str(directory),
            "--raiz-repositorios", str(directory),
            "--perfil-padrao", str(directory / "padrao.toml"),
            "--modelos", str(REPOSITORY / "modelos"),
        ]
        try:
            reference = run_server(
                [str(Path(java).resolve()), "-jar", str(options.jar.resolve()), *arguments],
                calls,
                environment,
            )
            migrated = run_server([str(rust), *arguments], calls, environment)
        except RuntimeError as error:
            print(error, file=sys.stderr)
            return 1

    identical = 0
    for (tool, arguments), expected, actual in zip(calls, reference, migrated):
        if expected == actual:
            identical += 1
        else:
            print(f"{tool} {arguments}\n  Java {expected!r}\n  Rust {actual!r}")
    print(f"{identical} de {len(calls)} chamadas produziram resultados idênticos.")
    return int(identical != len(calls))


if __name__ == "__main__":
    sys.exit(main())
