# Regras do fluxo CP → LE → SA → QA1 → QA2

Valem para todos os papéis, em todo ciclo. Cada brief aponta para este arquivo. Em conflito entre um brief e estas regras, o papel para e devolve `blocked` com a explicação.

## Papéis

| Papel | Faz | Não faz |
| --- | --- | --- |
| CP | Define a arquitetura e a linguagem de programação junto com o usuário. Escreve o `BRIEF-CP-<n>-<assunto>.md`. Faz a conferência final e o commit. | Não programa. Não aprova pelo texto dos relatórios. |
| LE | Recebe o brief do CP. Escreve o `BRIEF-SA-<n>.md`. Cria o SA como subagente real. Valida a entrega. Chama o QA1. | Não implementa no lugar do SA. Não escreve nem edita `BRIEF-QA*` ou `RELATORIO-QA*`. Não muda critério. |
| SA | Escreve os testes, implementa, roda os próprios testes e corrige. | Não faz QA. Não aprova a própria entrega. Não muda o escopo. |
| QA1 | Revisa uma cópia congelada, em outro chat e, se possível, outro provedor. | Não corrige código. Não lê a memória do autor. |
| QA2 | Opcional. Começa depois do relatório final do LE. Roda isolado. | O mesmo que o QA1. |

Quem exerce cada papel está em `/root/projetos/mcp/fluxo/papeis.toml` (ou no `papeis.toml` da pasta do fluxo).

## Arquitetura e linguagem de programação

Em qualquer arranjo, o usuário e o CP escolhem juntos a arquitetura e a linguagem de programação. O CP registra o acordo no bloco 4 do BRIEF-CP. O LE transmite as decisões ao SA no mesmo bloco do BRIEF-SA. O SA implementa o que foi acordado e o QA verifica a entrega com base nessas decisões.

LE, SA e revisores podem propor alternativas ao CP. Se for preciso tomar uma nova decisão ou mudar o acordo, a equipe aguarda a decisão conjunta do CP e do usuário antes de executar a parte afetada. O trabalho independente pode continuar. Trocar o modelo de um papel não altera o acordo.

## Regras inegociáveis

1. **Nada inventado.** Nenhum papel inventa informação, teste, métrica, medição ou evidência. O que não foi executado é registrado como não executado.
2. **Nada simulado.** Nenhum papel finge a execução de um subagente, de um QA ou de uma CLI indisponível. Papel indisponível vira `blocked`.
3. **Critério não muda para aprovar.** Só o CP muda critério de aceitação, e só no brief. LE, SA e QA usam o texto do `BRIEF-CP` como está.
4. **Escopo não cresce.** Ninguém amplia o escopo sem o CP. Mudança fora do pedido é achado, mesmo que funcione.
5. **Implementar não é validar.** Quem programa testa e corrige o próprio trabalho, e só isso. O QA nunca é o mesmo agente nem o mesmo chat de quem programou.
6. **Falha não é ignorada.** Todo achado recebe resposta: corrigido com evidência ou contestado com motivo.
7. **Sem conclusão sem prova.** `exit 0`, build verde ou "ok" de um modelo não aprovam nada sozinhos. Vale a evidência por critério.
8. **O QA julga contra o pedido do CP.** Não julga contra o `BRIEF-SA` nem contra a interpretação do LE. Lê os relatórios do autor só depois de formar a própria opinião.
9. **Testes antes do código.** O SA escreve os testes a partir dos critérios, antes de implementar.
10. **Teste não é enfraquecido.** Remover asserção, afrouxar valor esperado, desativar ou apagar teste só com pedido do SA (arquivo, diff e motivo) aprovado pelo LE **antes** da mudança. Avisar depois não vale. Acrescentar teste é livre.
11. **Escrita só nas pastas permitidas.** Cada brief lista as pastas de escrita. O projeto wiki e qualquer outro projeto não são tocados. `/root/.memoria`, `/root/.claude`, `/root/.codex` e `/root/.gemini` não são alterados.
12. **Git só local.** Sem remoto e sem `git push`. LE, SA e QA não fazem `git commit` nem `git tag`. O commit é do CP, depois da conferência.
13. **Java 25.** Todo projeto Java usa Java 25 (`maven.compiler.release` 25, bytecode 69).
14. **Modelo não é trocado em silêncio.** CLI ou modelo indisponível para o ciclo. O relatório declara o modelo efetivamente usado.
15. **Nomes de arquivo fixos.** `BRIEF-CP-<n>-<assunto>.md`, `BRIEF-SA-<n>[-k].md`, `RELATORIO-SA-<n>[-k].json`, `BRIEF-QA1-<n>[-k].md`, `RELATORIO-QA1-<n>[-k].json`, `BRIEF-LE-<n>-<k>.md`, `RELATORIO-LE-<n>[-k].json`, `CONFERENCIA-CP-<n>.md`. A barra e os scripts leem esses nomes.
16. **Limites não zeram.** São no máximo 3 rodadas de QA1 por ciclo `<n>`. Trocar de modelo, criar outro SA ou abrir outro número de ciclo para o mesmo pedido não zera a conta.
17. **Só o CP fala com o usuário.** Dúvida que muda objetivo, escopo ou critério volta ao CP como `blocked`.

## Estados finais

Todo relatório traz `verdict` e `estado`. Os dois precisam combinar. Relatório em que não combinam é inválido.

| `estado` | Quando | `verdict` |
| --- | --- | --- |
| `ENTREGAR` | Todos os critérios obrigatórios atendidos e verificados; testes obrigatórios passando; revisões especializadas exigidas aprovadas; nenhum achado P0, P1 ou P2 aberto; evidências da versão final. | `pass` |
| `CORRIGIR` | Há falha que o SA consegue resolver dentro do pedido. | `fail` (critério não atendido ou achado P0/P1) ou `concerns` (critérios atendidos, mas com achado P2) |
| `PENDENTE` | Falta informação essencial, ferramenta, acesso ou cota; critério obrigatório não verificado; falha sem correção possível dentro do pedido; limite de rodadas esgotado. | `blocked` |

- `concerns` só aparece em relatório de QA. O LE e o SA usam `pass`, `fail` ou `blocked` (o `fluxo.py` só segue adiante com `pass` ou `fail` do LE).
- Achado P3 não impede `pass`. Fica listado para o CP decidir.
- A regra do `fluxo.py` não muda: **volta ao SA** quando o `verdict` do QA é diferente de `pass` ou quando há achado P0, P1 ou P2.
- `PENDENTE` nunca é tratado como concluído. O relatório diz o impedimento, a evidência que existe e o que falta para continuar.
- O estado de cada relatório é o parecer daquele papel. O **estado final do ciclo** é o que o CP grava em `CONFERENCIA-CP-<n>.md`, depois de conferir os fatos.

Severidade dos achados: **P0** quebra crítica ou risco explorável; **P1** defeito provável em uso normal; **P2** caso de borda com efeito real; **P3** menor.

## Evidência presa à versão

1. **O SA entrega uma versão identificável.** O `RELATORIO-SA` registra o `HEAD`, a saída de `git status --porcelain` e o hash do manifesto dos arquivos entregues.
2. **O QA registra o que revisou.** O `RELATORIO-QA` traz `versao_revisada` com o `HEAD` da cópia e o SHA-256 do manifesto `copia-antes.sha256` gerado pelo `fluxo.py`.
3. **Toda evidência cita a versão.** Resultado de teste, medição ou captura sem versão não conta.
4. **Alteração posterior invalida.** Se um arquivo do manifesto mudar depois da revisão, as verificações afetadas deixam de valer e pedem nova rodada de QA. Isso vale também para correção pequena feita pelo LE ou pelo CP.
5. **Exceção única:** artefato gerado pelo build (por exemplo `target/` ou o jar de release) pode ser refeito, desde que o `BRIEF-CP` o liste como gerado e o CP o reconstrua e confira na conferência.
6. **Cópia alterada pelo QA anula a rodada.** Se a cópia congelada não bater com o manifesto ao fim do QA, o relatório não vale e o QA é refeito.
7. **O CP confere os fatos.** Antes de declarar `ENTREGAR`, o CP confere que o repositório real ainda bate com o manifesto da última rodada de QA aprovada, reexecuta o build e os testes, e confere no log que o LE criou de fato o SA.

## O que a conferência do CP registra

`CONFERENCIA-CP-<n>.md` traz: estado final (`ENTREGAR`, `CORRIGIR` ou `PENDENTE`); versão conferida (`HEAD` e hash do manifesto); resultado por critério, separando o que o CP confirmou do que é só alegado; rodadas de QA e seus vereditos; achados P3 e a decisão sobre cada um; pendências e limites; e o commit, quando houver.

## Revisores especializados depois do QA1

A tabela do bloco 3 do CP determina os papéis opcionais REVISOR-VISUAL,
REVISOR-PERFORMANCE, REVISOR-SEGURANCA e REVISOR-ACESSIBILIDADE.
Depois de QA1 aprovado, o fluxo executa etapas REV-<TIPO>, antes de QA2.
Um exigido sem papel configurado deixa o ciclo PENDENTE antes de qualquer revisor.
Todos rodam em sessão independente, isolada e com `MEMORIA_DESLIGADO=1`.

REV-VISUAL recebe somente brief próprio e `capturas/` com imagens/vídeos regulares
produzidos por QA1. Não recebe código, pedido integral ou relatórios do autor.
Sem capturas de QA1, fica PENDENTE. Logs e manifesto ficam fora da entrada visual.

Os relatórios REV seguem `BRIEF-REV.md` e `RELATORIOS.md`. `blocked`, ausência de
relatório ou cópia alterada produz PENDENTE. Reprovação ou P0–P2, incluindo
`problemas[].gravidade`, produz CORRIGIR e devolução fiel ao mesmo SA pelo LE.
Qualquer correção pode afetar os demais critérios: QA1 e todos os revisores exigidos
reavaliam a nova entrega. O limite de três rodadas vale por papel e não é reiniciado.

## Contrato dos modelos

O arquivo `modelos/CONTRATO` declara a versão do formato de briefs e relatórios
(atualmente `contrato = 1`). Mudou o formato de um modelo — campo, bloco, estado
ou nome de arquivo — suba `contrato` em `modelos/CONTRATO` e a constante
`ContratoModelos.SUPORTADO` no Orquestrador no mesmo par de ciclos; atualize as
regras e os testes e reinstale o Orquestrador. É obrigatório reinstalar para que
as CLIs usem a nova regra. Mudança só de redação, sem alterar formato, não exige
subir o contrato. O número do contrato é separado da versão do produto.

`fluxo.py verificar` trata `CONTRATO` ausente ou inválido como erro e bloqueia
`ciclo`, `qa` e `revisor` quando os modelos excedem o contrato suportado pelo jar.
Jar ausente, falha ou resposta inválida gera aviso: compatibilidade não conferida.
