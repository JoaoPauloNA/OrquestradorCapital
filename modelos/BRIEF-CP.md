# BRIEF-CP-<N> — <TITULO_CURTO>

<!-- Modelo do brief CP → LE. Salve como BRIEF-CP-<N>-<assunto>.md na pasta do fluxo.
     Troque todo <CAMPO> por texto real. Campo que não se aplica: escreva "Não se aplica" e o motivo.
     Não mude os títulos dos oito blocos nem a ordem. Apague estes comentários antes de gravar. -->

Fluxo automático (`/root/projetos/mcp/fluxo/fluxo.py`). Regras comuns: `/root/projetos/mcp/fluxo/modelos/REGRAS-DO-FLUXO.md` (leia antes de começar).

| Papel | Quem | Modelo e esforço | Fixado pelo usuário? |
| --- | --- | --- | --- |
| CP | <CP_QUEM> | <CP_MODELO> | <SIM_OU_NAO> |
| LE (você) | <LE_CLI> | <LE_MODELO>, esforço <LE_ESFORCO> | <SIM_OU_NAO> |
| SA | subagente criado pelo LE (<SA_MODO>) | herda o do LE | <SIM_OU_NAO> |
| QA1 | <QA1_CLI>, chamado com `fluxo.py qa` | <QA1_MODELO> | <SIM_OU_NAO> |
| QA2 | <QA2_CLI_OU_DESLIGADO> | <QA2_MODELO_OU_TRACO> | <SIM_OU_NAO> |

<!-- Preencha a tabela com a saída de: python3 /root/projetos/mcp/fluxo/fluxo.py papeis --pasta <PASTA_DO_FLUXO>
     Não escreva de memória. Modelo fixado pelo usuário não é trocado: indisponível vira blocked. -->

## 1. Contexto

- Situação atual: <SITUACAO_ATUAL>
- Projeto e repositório: `<REPO>` (Git local, ramo `<RAMO>`, HEAD `<HEAD_INICIAL>`; sem remoto).
- Pasta do fluxo: `<PASTA_DO_FLUXO>`.
- Materiais para ler inteiros: <ARQUIVOS_DE_REFERENCIA>
- Decisões anteriores que continuam valendo: <DECISOES_ANTERIORES>
- Lições de ciclos anteriores que se aplicam: <LICOES_OU_NENHUMA>

## 2. Objetivo e escopo

- Objetivo: <OBJETIVO>
- Etapa pedida: <INVESTIGACAO_PLANEJAMENTO_IMPLEMENTACAO_OU_VALIDACAO>
- Incluído: <ITENS_INCLUIDOS>
- Fora do escopo: <ITENS_EXCLUIDOS>

## 3. Requisitos e prioridades

<!-- Um requisito por linha, com id curto. O critério precisa ser observável: comando, entrada e resultado esperado.
     O LE copia esta tabela para o BRIEF-SA sem resumir. O QA julga contra ela. -->

| Id | Requisito | Critério de aceitação (observável) | Como verificar | Obrigatório |
| --- | --- | --- | --- | --- |
| <R1> | <REQUISITO> | <CRITERIO> | <COMANDO_OU_TESTE> | sim |
| <R2> | <REQUISITO> | <CRITERIO> | <COMANDO_OU_TESTE> | <SIM_OU_NAO> |

Ordem de prioridade, se houver conflito: <PRIORIDADE>

### Revisores especializados exigidos por esta tarefa

<!-- Opcional. Deixe "não" em todos quando a tarefa não precisar. Revisor exigido e não executado impede ENTREGAR. -->

| Revisor | Exigido | O que recebe | Critério e limite | Evidência esperada |
| --- | --- | --- | --- | --- |
| Crítico visual | <SIM_OU_NAO> | só imagens, capturas e vídeos; nunca o código nem os relatórios do autor | <CRITERIO_VISUAL> | lista de problemas com gravidade e a captura de cada um |
| Performance | <SIM_OU_NAO> | a cópia congelada e o ambiente de medição | <METRICA_E_LIMITE> | comando, condições de execução e valores medidos |
| Segurança | <SIM_OU_NAO> | a cópia congelada | <SUPERFICIE_E_CRITERIO> | caso de ataque, esperado e obtido |
| Acessibilidade | <SIM_OU_NAO> | a tela em execução ou as capturas | <CRITERIO_DE_ACESSIBILIDADE> | item conferido, resultado e captura |

## 4. Restrições e ambiente

- Arquitetura acordada entre o usuário e o CP — <ARQUITETURA_ACORDADA>
- Linguagem de programação acordada e build — <LINGUAGEM_E_BUILD>. Projeto Java usa **Java 25** (`maven.compiler.release` 25, bytecode 69; JDK em `<JAVA_HOME>`).
- Comando de build e testes, exato:
  ```text
  <COMANDO_DE_BUILD>
  ```
- Servidor compartilhado: <LIMITES_DE_RECURSO>
- **Escrita permitida** (somente nestes caminhos):

  | Caminho | Quem escreve | O quê |
  | --- | --- | --- |
  | `<REPO>` | SA | código, testes e documentação do pedido |
  | `<PASTA_DO_FLUXO>` | LE e SA | `BRIEF-SA-<N>*.md`, `RELATORIO-SA-<N>*.json`, `RELATORIO-LE-<N>*.json`, logs `le<N>-*`, temporários `le<N>-tmp-*` |
  | <OUTRO_CAMINHO_OU_NENHUM> | <QUEM> | <O_QUE> |

- Somente leitura: <CAMINHOS_SOMENTE_LEITURA>
- **Proibido:**
  - alterar o projeto wiki ou qualquer projeto fora da tabela acima (<OUTROS_PROJETOS_CITADOS>);
  - alterar `/root/.memoria`, `/root/.claude`, `/root/.codex`, `/root/.gemini`;
  - `git commit`, `git tag`, `git push` e qualquer remoto (o commit é do CP, depois da conferência);
  - executar `claude`, `codex` ou `agy` reais pelos testes;
  - escrever ou editar `BRIEF-QA*` e `RELATORIO-QA*` (quem os gera é o `fluxo.py`);
  - enfraquecer teste para passar;
  - <OUTRAS_PROIBICOES_OU_NENHUMA>
- Artefatos gerados pelo build que podem ser refeitos depois do QA sem invalidar a revisão: <ARTEFATOS_GERADOS_OU_NENHUM>

## 5. Autonomia e lacunas

- Decisões delegadas ao LE e ao SA dentro da arquitetura e da linguagem acordadas — <DECISOES_DELEGADAS>
- Propostas de mudança de arquitetura ou linguagem voltam ao CP para decisão conjunta com o usuário antes da implementação.
- Suposições já assumidas pelo CP: <SUPOSICOES_OU_NENHUMA>
- Pendências conhecidas: <PENDENCIAS_OU_NENHUMA>
- Lacuna que muda objetivo, escopo ou critério: pare a parte afetada e devolva `blocked` com a pergunta. Só o CP fala com o usuário.
- Requisito inviável: implemente o que for possível, explique o restante e classifique como `PENDENTE`. `blocked` total só se <CONDICAO_DE_BLOQUEIO_TOTAL>.

## 6. Execução e validação

1. **LE prepara.** Leia este brief e os materiais do bloco 1. Registre a linha de base: `HEAD`, `git status --porcelain` e o resultado do build antes de qualquer mudança (log em `<PASTA_DO_FLUXO>/le<N>-build-antes.log`).
2. **LE → SA.** Escreva `BRIEF-SA-<N>.md` a partir de `/root/projetos/mcp/fluxo/modelos/BRIEF-SA.md`. Copie a tabela de requisitos do bloco 3 e as restrições do bloco 4 **sem resumir nem reescrever**. Crie o SA como subagente real. Se não conseguir criar, devolva `blocked`: não implemente no lugar dele.
3. **SA executa.** Testes antes do código, derivados dos critérios; implementação; build; correção. Entrega `RELATORIO-SA-<N>.json`.
4. **LE valida.** Reexecute o build e os testes por conta própria. Leia o diff inteiro. Confira: a prova de testes antes do código; nenhum teste enfraquecido; nenhuma escrita fora do bloco 4; cada critério com evidência. Achado do LE volta ao mesmo SA. Esta validação não substitui o QA1.
5. **QA1.** Chame o QA1 com o comando indicado no prompt. Não edite o código enquanto o QA1 roda nem depois dele.
6. **Correção.** Se o comando devolver `volta_ao_sa: true`, escreva `BRIEF-SA-<N>-<k>.md` a partir de `/root/projetos/mcp/fluxo/modelos/DEVOLUCAO-QA.md`, com os achados copiados do relatório do QA1 sem alteração. O mesmo SA responde cada achado e grava `RELATORIO-SA-<N>-<k>.json`. Valide e chame o QA1 de novo. Limite: 3 rodadas de QA1 no ciclo. Esgotado o limite, o estado é `PENDENTE`.
7. **Lições.** Para cada achado de QA corrigido, registre a lição como o prompt indica.
8. **LE fecha.** Grave `RELATORIO-LE-<N>.json` só no fim. <QA2_PASSO_OU_NAO_SE_APLICA>

## 7. Critérios de conclusão

- **ENTREGAR** (`verdict: "pass"`), somente se tudo abaixo for verdade:
  - todos os requisitos obrigatórios do bloco 3 atendidos, cada um com evidência;
  - build e todos os testes passando, com o comando do bloco 4;
  - última rodada de QA1 com `pass` e sem achado P0, P1 ou P2;
  - revisores especializados exigidos aprovados;
  - evidências da mesma versão que o QA1 revisou (nenhum arquivo do manifesto mudou depois);
  - nenhuma escrita fora do bloco 4 e nenhum commit;
  - <CRITERIOS_ESPECIFICOS_DA_TAREFA>
- **CORRIGIR** (`verdict: "fail"`): requisito obrigatório não atendido, teste falhando, teste enfraquecido, mudança fora do escopo ou achado P0, P1 ou P2 ainda aberto, com rodadas disponíveis.
- **PENDENTE** (`verdict: "blocked"`): informação essencial ausente; CLI, modelo, cota ou ferramenta indisponível; requisito obrigatório não verificado; revisor exigido não executado; SA não criado; limite de rodadas esgotado. Informe o impedimento, a evidência disponível e o que falta.

Critério não é alterado para aprovar. Achado P3 fica listado para o CP decidir.

## 8. Entregáveis e evidências

- No repositório `<REPO>`, sem commit: <ENTREGAVEIS_NO_REPO>
- Na pasta do fluxo `<PASTA_DO_FLUXO>`:
  - `BRIEF-SA-<N>.md` e, se houver correção, `BRIEF-SA-<N>-<k>.md`;
  - `RELATORIO-SA-<N>.json` e `RELATORIO-SA-<N>-<k>.json`;
  - `RELATORIO-LE-<N>.json`, no formato de `/root/projetos/mcp/fluxo/modelos/RELATORIOS.md` (campos `verdict`, `estado`, `versao_entregue`, `papeis`, `subagente_criado`, `criterios` com evidência, `build`, `vereditos_qa1`, `arquivos_alterados`, `decisoes`, `limites`);
  - logs `le<N>-*` citados como evidência.
- <OUTROS_ENTREGAVEIS_OU_NENHUM>

<!-- Antes de gravar, confira (checklist da seção 10 do padrão de prompts):
     [ ] intenção e etapa do usuário preservadas       [ ] nenhum <CAMPO> sobrando
     [ ] prioridades, restrições e exclusões presentes [ ] nada inventado (ferramenta, autorização, métrica)
     [ ] todo requisito tem critério observável e forma de verificar
     [ ] ENTREGAR, CORRIGIR e PENDENTE são verificáveis [ ] o brief funciona sem a conversa com o usuário -->
