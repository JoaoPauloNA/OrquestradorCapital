# Devolução do <PAPEL_QA> ao SA — ciclo CP-<N>, correção <K>

<!-- Modelo da devolução QA → SA. Não cria nome de arquivo novo. Veja "Como este modelo vira arquivo" no fim.
     Os achados são COPIADOS do relatório do QA, campo por campo. Quem monta a devolução não resume,
     não suaviza, não reordena por opinião e não retira achado. Apague os comentários antes de gravar. -->

| Campo | Valor |
| --- | --- |
| De | <PAPEL_QA> (<QA_CLI> <QA_MODELO>), rodada <RODADA_DO_QA> |
| Para | SA (o mesmo que implementou; se ele não existir mais, um SA novo, e isso fica registrado) |
| Cópia para | LE |
| Relatório de origem | `<PASTA_DO_FLUXO>/<RELATORIO_QA>` |
| Veredito do QA | `<VERDICT>` / `<ESTADO>` |
| Versão revisada | HEAD `<HEAD_REVISADO>`, manifesto `<MANIFESTO_SHA256>` |
| Pedido original | `<PASTA_DO_FLUXO>/<BRIEF_CP>` (valem todos os requisitos, restrições e proibições) |
| Regras comuns | `/root/projetos/mcp/fluxo/modelos/REGRAS-DO-FLUXO.md` |
| Rodadas de QA usadas | <RODADAS_USADAS> de 3 |

## Achados a responder (P0, P1 e P2)

<!-- Um bloco por achado, na ordem P0, P1, P2. Copie do campo "achados" do relatório do QA. -->

### <ID_DO_ACHADO> — <SEVERIDADE>

- Onde: `<ARQUIVO_E_LINHA>`
- Critério do pedido: <ID_DO_CRITERIO>
- Problema: <PROBLEMA>
- Reprodução: <REPRODUCAO>
- Esperado: <ESPERADO>
- Obtido: <OBTIDO>
- Evidência do QA: <EVIDENCIA>
- Sugestão do QA (não é obrigação): <SUGESTAO>

## Achados P3

<!-- Liste os P3 do relatório. Padrão: "não corrigir nesta rodada; o CP decide".
     Só entra como obrigatório o P3 que o CP mandou corrigir, e isso fica escrito aqui. -->

| Id | Onde | Problema | Corrigir nesta rodada? |
| --- | --- | --- | --- |
| <ID_DO_ACHADO> | `<ARQUIVO_E_LINHA>` | <PROBLEMA> | <NAO_CP_DECIDE_OU_SIM_POR_ORDEM_DO_CP> |

## O que o SA faz

1. Leia o pedido original e esta devolução inteira. Não leia a devolução como resumo do LE: os achados são o texto do QA.
2. Para **cada** achado P0, P1 e P2, escolha uma resposta:
   - **corrigido**: repita a reprodução do QA e confirme a falha; escreva um teste automatizado que falha por esse defeito; guarde a saída da falha em `<PASTA_DO_FLUXO>/le<N>-sa-regressao-<K>.log`; corrija; mostre o teste passando. O teste fica na suíte.
   - **contestado**: explique por que não é defeito, citando o trecho do pedido original e uma evidência executada (comando e saída). "Funciona para mim" sem evidência não vale. Não altere o código desse achado.
3. Não deixe achado sem resposta. Não responda vários achados com uma frase só.
4. Corrija só o que os achados pedem. Mudança fora deles é escopo novo e precisa do LE.
5. Não enfraqueça teste para o achado sumir. Mudança em teste existente só com aprovação prévia do LE.
6. Rode o build completo do pedido, com todos os testes, até passar.
7. Grave **um relatório novo**: `<PASTA_DO_FLUXO>/RELATORIO-SA-<N>-<K>.json`. Não sobrescreva os anteriores. Sem relatório novo, o fluxo não repete o QA.
8. Entregue e pare de editar. O QA revisa uma cópia congelada.

Valem as mesmas pastas de escrita e proibições do `BRIEF-SA-<N>.md`: escrita só em `<REPO>` e `<PASTA_DO_FLUXO>`; projeto Java em Java 25; sem commit, tag ou push; sem tocar no projeto wiki nem em outros projetos.

## Formato da resposta

O `RELATORIO-SA-<N>-<K>.json` segue o formato do `BRIEF-SA-<N>.md`, com `"rodada": <K>`, e acrescenta:

```json
"devolucao": { "origem": "<RELATORIO_QA>", "brief": "BRIEF-SA-<N>-<K>.md" },
"respostas_aos_achados": [
  {
    "id": "<ID_DO_ACHADO>",
    "severidade": "P1",
    "resposta": "corrigido",
    "reproduzido_antes": true,
    "correcao": "o que mudou, com arquivo:linha",
    "teste_de_regressao": "Classe#metodo",
    "evidencia_falha_antes": "<PASTA_DO_FLUXO>/le<N>-sa-regressao-<K>.log",
    "evidencia_passa_depois": "log do build ou saída do teste"
  },
  {
    "id": "<ID_DO_ACHADO>",
    "severidade": "P2",
    "resposta": "contestado",
    "motivo": "por que não é defeito",
    "trecho_do_pedido": "citação do BRIEF-CP",
    "evidencia": "comando e saída"
  }
]
```

A lista tem exatamente um item por achado P0, P1 e P2 desta devolução, com o mesmo `id`.

## O que o LE faz com a cópia

- Confere que há uma resposta por achado e que cada "corrigido" tem teste que falhava antes e passa depois.
- Reexecuta o build.
- Não decide a contestação: ela vai ao mesmo QA no reteste. Se o QA recusar a contestação e o SA mantiver a posição, o achado segue aberto para o CP decidir na conferência.
- Copia `respostas_aos_achados` para o `RELATORIO-LE` (campo `achados_respondidos`) e chama o QA de novo.
- Não edita o código para "ajudar". Correção é do SA.

## Como este modelo vira arquivo

Nenhum prefixo novo é criado. A devolução é o **corpo** de arquivos que já existem. O número `<K>` é o da próxima rodada do QA: a rodada 1 reprova, a correção é `-2`, e o reteste grava `RELATORIO-<PAPEL_QA>-<N>-2.json`.

| Situação | Quem grava | Arquivo |
| --- | --- | --- |
| O LE ainda está rodando e o comando `fluxo.py qa` devolveu `volta_ao_sa: true` | LE | `BRIEF-SA-<N>-<K>.md`, com este modelo preenchido. O LE é o autor do arquivo, então já tem a cópia. |
| O LE já terminou e o `fluxo.py ciclo` reabre a correção | `fluxo.py` | `BRIEF-LE-<N>-<K>.md`, com este modelo preenchido (é a cópia do LE). O LE novo grava `BRIEF-SA-<N>-<K>.md` repetindo os achados sem alteração. |
| O defeito foi achado pelo CP na conferência | CP | `BRIEF-LE-<N>-<K>.md`, com este modelo; no campo "De" entra "CP (conferência)" e o relatório de origem é o texto da reprodução do CP. |

Respostas: sempre em `RELATORIO-SA-<N>-<K>.json`. Fechamento da rodada pelo LE: `RELATORIO-LE-<N>-<K>.json` quando houve `BRIEF-LE-<N>-<K>.md`; senão, no `RELATORIO-LE-<N>.json` final.
