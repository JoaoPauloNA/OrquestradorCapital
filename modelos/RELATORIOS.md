# Formato dos relatórios do fluxo

Três relatórios, todos em JSON, na pasta do fluxo: `RELATORIO-SA-<n>[-k].json`, `RELATORIO-QA1-<n>[-k].json` (e `RELATORIO-QA2-<n>[-k].json`) e `RELATORIO-LE-<n>[-k].json`.

## Regras comuns aos três

1. **`verdict`** é obrigatório, em minúsculas. É o campo que o `fluxo.py`, a barra e o Orquestrador leem.
2. **`estado`** é obrigatório e combina com o `verdict`:

   | `verdict` | `estado` | Quem pode usar |
   | --- | --- | --- |
   | `pass` | `ENTREGAR` | SA, QA, LE |
   | `concerns` | `CORRIGIR` | só QA |
   | `fail` | `CORRIGIR` | SA, QA, LE |
   | `blocked` | `PENDENTE` | SA, QA, LE |

   Par diferente desses torna o relatório inválido.
3. **Critérios** têm `id` igual ao do `BRIEF-CP`, `atendido` (verdadeiro ou falso), `evidencia` (uma frase, nunca vazia) e `evidencias` (lista com pelo menos um item quando `atendido` é verdadeiro).
4. **Item de `evidencias`:** `tipo` (`codigo`, `teste`, `comando`, `arquivo`, `medicao` ou `captura`), `ref` (arquivo:linha, `Classe#metodo`, comando ou caminho do log) e `resultado` (o que foi observado). Evidência é sempre da versão registrada no relatório.
5. **Achados** têm `severidade` `P0`, `P1`, `P2` ou `P3`, `arquivo` (ou `onde`) e `evidencia`.
6. **`modelo_efetivamente_usado`** é o modelo real, não o nome do papel.
7. **`limites`** lista o que não foi verificado e por quê. Lista vazia significa "nada ficou sem verificar".
8. Nada é inventado. Campo sem valor real fica `null` e entra em `limites`.
9. Relatório de rodada nova é arquivo novo. Os anteriores não são sobrescritos.

### Regra "volta ao SA" (igual à do `fluxo.py`)

Um `RELATORIO-QA` devolve o trabalho ao SA quando:

- o arquivo não existe ou não é JSON válido; ou
- `verdict` é diferente de `pass`; ou
- existe achado com `severidade` `P0`, `P1` ou `P2`.

Por isso um QA com achado P2 usa `concerns`, e não `pass`. Achado P3 não devolve.

## RELATORIO-SA

Escrito pelo SA. Diz o que foi entregue e com que prova. Não é aprovação.

| Campo | Obrigatório | Conteúdo |
| --- | --- | --- |
| `verdict`, `estado` | sim | `pass`/`ENTREGAR` = pronto para o LE validar; `blocked`/`PENDENTE` = algo obrigatório ficou sem fazer. O SA não entrega com teste falhando. |
| `papel`, `ciclo`, `rodada` | sim | `"SA"`, `"CP-<n>"`, número da rodada (1 na primeira). |
| `modelo_efetivamente_usado` | sim | |
| `versao_entregue` | sim | `repositorio`, `head`, `git_status` (linhas), `manifesto` (caminho), `manifesto_sha256`. |
| `testes_primeiro` | sim | `log_vermelho`, `hashes_dos_testes`, `resultado_inicial`. |
| `mudancas_em_testes` | sim (pode ser `[]`) | Toda mudança em teste já existente ou já registrado: `arquivo`, `o_que_mudou`, `motivo`, `aprovado_pelo_le_antes`. |
| `criterios` | sim | Ver regras comuns. |
| `build` | sim | `comando`, `resultado`, `log`, `testes`, `falhas`, `erros`, `ignorados`. |
| `arquivos_alterados`, `decisoes`, `escopo`, `limites` | sim | `escopo`: `escrita_so_nas_pastas_permitidas`, `sem_commit`. |
| `devolucao`, `respostas_aos_achados` | só em correção | Uma resposta por achado P0–P2 da devolução: `corrigido` (com teste de regressão e evidência) ou `contestado` (com motivo e evidência). |

Exemplo curto (rodada de correção):

```json
{
  "verdict": "pass",
  "estado": "ENTREGAR",
  "papel": "SA",
  "ciclo": "CP-7",
  "rodada": 2,
  "modelo_efetivamente_usado": "gpt-6.1-sol",
  "versao_entregue": {
    "repositorio": "/root/projetos/mcp/exemplo",
    "head": "6448bf6",
    "git_status": [" M src/main/java/Exemplo.java", "?? src/test/java/ExemploBordaTest.java"],
    "manifesto": "/root/projetos/mcp/conversao/le7-sa-manifesto-2.sha256",
    "manifesto_sha256": "9f2c..."
  },
  "testes_primeiro": {
    "log_vermelho": "/root/projetos/mcp/conversao/le7-sa-regressao-2.log",
    "hashes_dos_testes": "/root/projetos/mcp/conversao/le7-sa-testes-antes-2.sha256",
    "resultado_inicial": "ExemploBordaTest#recusaCaminhoVazio falhou: esperado erro, obtido sucesso"
  },
  "mudancas_em_testes": [],
  "criterios": [
    {
      "id": "R1",
      "atendido": true,
      "evidencia": "Caminho vazio é recusado com mensagem clara.",
      "evidencias": [
        { "tipo": "teste", "ref": "ExemploBordaTest#recusaCaminhoVazio", "resultado": "passou" },
        { "tipo": "codigo", "ref": "src/main/java/Exemplo.java:41", "resultado": "validação antes da leitura" }
      ]
    }
  ],
  "build": { "comando": "mvn -o -B verify", "resultado": "BUILD SUCCESS", "log": "/root/projetos/mcp/conversao/le7-sa-build-2.log", "testes": 17, "falhas": 0, "erros": 0, "ignorados": 0 },
  "arquivos_alterados": ["src/main/java/Exemplo.java", "src/test/java/ExemploBordaTest.java"],
  "decisoes": [],
  "escopo": { "escrita_so_nas_pastas_permitidas": true, "sem_commit": true },
  "devolucao": { "origem": "RELATORIO-QA1-7.json", "brief": "BRIEF-SA-7-2.md" },
  "respostas_aos_achados": [
    {
      "id": "QA1-7-A1",
      "severidade": "P2",
      "resposta": "corrigido",
      "reproduzido_antes": true,
      "correcao": "Exemplo.java:41 valida caminho vazio",
      "teste_de_regressao": "ExemploBordaTest#recusaCaminhoVazio",
      "evidencia_falha_antes": "/root/projetos/mcp/conversao/le7-sa-regressao-2.log",
      "evidencia_passa_depois": "/root/projetos/mcp/conversao/le7-sa-build-2.log"
    }
  ],
  "limites": []
}
```

## RELATORIO-QA (QA1 e QA2)

Escrito pelo QA, dentro da pasta dele; o `fluxo.py` copia para a pasta do fluxo. O formato completo está no `BRIEF-QA.md`.

| Campo | Obrigatório | Conteúdo |
| --- | --- | --- |
| `verdict`, `estado` | sim | `pass`, `concerns`, `fail` ou `blocked`, com o estado correspondente. |
| `papel`, `ciclo`, `modelo_efetivamente_usado` | sim | |
| `versao_revisada` | sim | `copia`, `head`, `alteracoes_nao_commitadas`, `manifesto`, `manifesto_sha256`. Sem este campo, a revisão não está presa a versão nenhuma e não vale. |
| `criterios` | sim | Além dos campos comuns, `resultado`: `aprovado`, `corrigir` ou `nao_verificado`. |
| `build` | sim | `comando`, `resultado`, `testes`. |
| `testes_adversariais` | sim | `caso`, `criterio`, `esperado`, `obtido`, `passou`. |
| `qualidade_dos_testes` | sim | Por critério: `testes`, `assercoes_conferem_o_resultado`, `falharia_com_a_regra_errada`, `prova`. |
| `testes_enfraquecidos` | sim (pode ser `[]`) | `arquivo`, `o_que_mudou`, `aprovacao_do_le_registrada`. |
| `revisoes_especializadas` | sim (pode ser `[]`) | `tipo`, `exigida`, `resultado` (`aprovada`, `reprovada`, `nao_executada`), `condicoes`, `evidencia`. |
| `achados` | sim (pode ser `[]`) | `id`, `severidade`, `arquivo`, `criterio`, `problema`, `reproducao`, `esperado`, `obtido`, `evidencia`, `sugestao`. |
| `reteste_dos_achados` | só em reteste | `id`, `situacao` (`corrigido`, `nao_corrigido`, `contestacao_aceita`, `contestacao_recusada`), `evidencia`. |
| `comparacao_com_o_autor`, `limites` | sim | |

Exemplo curto:

```json
{
  "verdict": "concerns",
  "estado": "CORRIGIR",
  "papel": "QA1",
  "ciclo": "CP-7",
  "modelo_efetivamente_usado": "Gemini 4 Hydrogen (High)",
  "versao_revisada": {
    "copia": "/root/projetos/mcp/conversao/cp7-qa1/exemplo",
    "head": "6448bf6",
    "alteracoes_nao_commitadas": 5,
    "manifesto": "/root/projetos/mcp/conversao/cp7-qa1/copia-antes.sha256",
    "manifesto_sha256": "41ab..."
  },
  "criterios": [
    {
      "id": "R1",
      "atendido": true,
      "resultado": "aprovado",
      "evidencia": "Leitura dentro da raiz funciona e fora dela é recusada.",
      "evidencias": [ { "tipo": "comando", "ref": "java -jar target/exemplo.jar --raiz /tmp/x ler ../fora", "resultado": "saída 2, 'caminho fora da raiz'" } ]
    }
  ],
  "build": { "comando": "mvn -o -B verify", "resultado": "BUILD SUCCESS", "testes": "16 rodados, 0 falhas, 0 ignorados" },
  "testes_adversariais": [
    { "caso": "caminho vazio", "criterio": "R1", "esperado": "erro com mensagem", "obtido": "sucesso lendo a raiz inteira", "passou": false }
  ],
  "qualidade_dos_testes": [
    { "criterio": "R1", "testes": ["ExemploTest#recusaForaDaRaiz"], "assercoes_conferem_o_resultado": true, "falharia_com_a_regra_errada": "sim (provado)", "prova": "sem a checagem da raiz em cópia temporária, o teste falhou", "observacao": "não cobre caminho vazio" }
  ],
  "testes_enfraquecidos": [],
  "revisoes_especializadas": [],
  "achados": [
    {
      "id": "QA1-7-A1",
      "severidade": "P2",
      "arquivo": "src/main/java/Exemplo.java:41",
      "criterio": "R1",
      "problema": "Caminho vazio é aceito e lê a raiz inteira.",
      "reproducao": "java -jar target/exemplo.jar --raiz /tmp/x ler ''",
      "esperado": "erro 'caminho obrigatório'",
      "obtido": "saída 0 com a lista da raiz",
      "evidencia": "/root/projetos/mcp/conversao/cp7-qa1/qa1-caminho-vazio.log",
      "sugestao": "validar antes de resolver o caminho"
    }
  ],
  "comparacao_com_o_autor": "O SA declarou R1 atendido; o caso de caminho vazio não estava nos testes dele.",
  "limites": []
}
```

## RELATORIO-LE

Escrito pelo LE, só no fim (e um por rodada de correção aberta por `BRIEF-LE-<n>-<k>.md`). Consolida a entrega para o CP.

| Campo | Obrigatório | Conteúdo |
| --- | --- | --- |
| `verdict`, `estado` | sim | `pass`/`ENTREGAR` só com a última rodada de QA1 em `pass`. `blocked`/`PENDENTE` quando o QA1 não pôde rodar, o SA não foi criado ou o limite de rodadas acabou. Sem `concerns`. |
| `papel`, `ciclo`, `brief_cp` | sim | |
| `papeis` | sim | Quem fez LE, SA e QA1, com o modelo efetivamente usado. |
| `subagente_criado` | sim | Verdadeiro ou falso, com `delegacao` (`id` do subagente, `brief`, `relatorios`, `implementacao_pelo_le: false`). |
| `versao_entregue` | sim | `repositorio`, `head`, `git_status`, `manifesto_sha256_revisado_pelo_qa` (igual ao `versao_revisada.manifesto_sha256` da última rodada de QA) e `alterado_depois_do_qa` (verdadeiro ou falso, com a lista do que mudou). |
| `linha_de_base` | sim | `head`, `git_status` e build antes da mudança. |
| `criterios` | sim | Ver regras comuns. Evidência do LE é a que ele mesmo reexecutou. |
| `build` | sim | Build reexecutado pelo LE: `comando`, `resultado`, `log`, `testes`, `falhas`, `erros`, `ignorados`. |
| `validacao_le` | sim | `diff_lido`, `testes_primeiro_conferido`, `testes_enfraquecidos` (lista), `excecoes_de_teste_aprovadas` (lista com arquivo, motivo e momento da aprovação), `escopo_conferido`. |
| `vereditos_qa1` | sim | Lista com o JSON que cada chamada de `fluxo.py qa` imprimiu (`rodada`, `veredito`, `copia_intacta`, `volta_ao_sa`, `relatorio`). |
| `rodadas_qa1` | sim | `usadas` e `maximo` (3). |
| `achados_respondidos` | sim (pode ser `[]`) | Cópia de `respostas_aos_achados` do SA, mais a `situacao` dada pelo QA no reteste. |
| `achados_abertos` | sim (pode ser `[]`) | P3 e contestações não resolvidas, para o CP decidir. |
| `revisoes_especializadas` | sim (pode ser `[]`) | Cópia do QA; exigida e não executada impede `pass`. |
| `licoes_registradas`, `arquivos_alterados`, `decisoes`, `limites` | sim | |
| `pendencia` | só em `PENDENTE` | `impedimento`, `evidencia`, `o_que_falta`, `comando_para_retomar`. |

Exemplo curto:

```json
{
  "verdict": "pass",
  "estado": "ENTREGAR",
  "papel": "LE",
  "ciclo": "CP-7",
  "brief_cp": "/root/projetos/mcp/conversao/BRIEF-CP-7-exemplo.md",
  "papeis": { "LE": "codex gpt-6.1-sol", "SA": "subagente do LE, mesmo modelo", "QA1": "agy gemini-4-hydrogen-high" },
  "subagente_criado": true,
  "delegacao": { "id": "/root/sa_exemplo_7", "brief": "BRIEF-SA-7.md", "relatorios": ["RELATORIO-SA-7.json", "RELATORIO-SA-7-2.json"], "implementacao_pelo_le": false },
  "versao_entregue": {
    "repositorio": "/root/projetos/mcp/exemplo",
    "head": "6448bf6",
    "git_status": [" M src/main/java/Exemplo.java", "?? src/test/java/ExemploBordaTest.java"],
    "manifesto_sha256_revisado_pelo_qa": "77c0...",
    "alterado_depois_do_qa": false
  },
  "linha_de_base": { "head": "6448bf6", "git_status": [], "build": "BUILD SUCCESS, 16 testes" },
  "criterios": [
    {
      "id": "R1",
      "atendido": true,
      "evidencia": "Raiz respeitada, inclusive com caminho vazio.",
      "evidencias": [ { "tipo": "teste", "ref": "ExemploBordaTest#recusaCaminhoVazio", "resultado": "passou no build do LE" } ]
    }
  ],
  "build": { "comando": "mvn -o -B verify", "resultado": "BUILD SUCCESS", "log": "/root/projetos/mcp/conversao/le7-build-le.log", "testes": 17, "falhas": 0, "erros": 0, "ignorados": 0 },
  "validacao_le": { "diff_lido": true, "testes_primeiro_conferido": true, "testes_enfraquecidos": [], "excecoes_de_teste_aprovadas": [], "escopo_conferido": true },
  "vereditos_qa1": [
    { "papel": "QA1", "rodada": 1, "veredito": "concerns", "copia_intacta": true, "volta_ao_sa": true, "relatorio": "RELATORIO-QA1-7.json" },
    { "papel": "QA1", "rodada": 2, "veredito": "pass", "copia_intacta": true, "volta_ao_sa": false, "relatorio": "RELATORIO-QA1-7-2.json" }
  ],
  "rodadas_qa1": { "usadas": 2, "maximo": 3 },
  "achados_respondidos": [ { "id": "QA1-7-A1", "severidade": "P2", "resposta": "corrigido", "situacao": "corrigido" } ],
  "achados_abertos": [],
  "revisoes_especializadas": [],
  "licoes_registradas": ["entrada-vazia-e-entrada: valide o valor vazio antes de resolver caminhos"],
  "arquivos_alterados": ["src/main/java/Exemplo.java", "src/test/java/ExemploBordaTest.java"],
  "decisoes": [],
  "limites": []
}
```

## Compatibilidade com o que já existe

- Nenhum campo lido hoje mudou de nome: `verdict`, `achados[].severidade`, `achados[].arquivo`, `achados[].evidencia`, `criterios[].evidencia`.
- `criterios[].evidencia` continua existindo como frase, porque o Orquestrador exige esse campo não vazio. A lista nova é `evidencias`.
- `estado`, `versao_revisada`, `versao_entregue` e `evidencias` são acréscimos. Relatórios antigos, sem eles, continuam legíveis pela barra e pelo `fluxo.py`.
- `concerns` já é aceito pelo Orquestrador (`relatorio_validar`) e, no `fluxo.py`, já cai na regra "diferente de `pass` volta ao SA".

## RELATORIO-REV (revisores especializados)

`RELATORIO-REV-<TIPO>-<n>[-k].json` usa o mesmo contrato do QA: `verdict`, `estado`,
`versao_revisada`, `criterios` com evidências e `achados` (inclusive lista vazia).
Tipos: VISUAL, PERFORMANCE, SEGURANCA e ACESSIBILIDADE. O modelo é `BRIEF-REV.md`.
O VISUAL declara também `problemas` como lista, cada item com `gravidade` P0–P3 e `captura`.
O visual só referencia capturas e vídeos; nunca arquivos de código ou textos do autor.
P0–P2 em `achados[].severidade` ou `problemas[].gravidade` devolve ao SA por meio do LE.
Sem relatório, blocked ou cópia alterada produz PENDENTE. Após correção, QA1 e os revisores
exigidos conferem novamente a versão; cada papel tem limite de três rodadas.
