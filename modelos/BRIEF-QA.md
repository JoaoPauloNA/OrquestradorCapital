# BRIEF-{papel}-{n} — {papel} independente do ciclo CP-{id}

Gerado automaticamente pelo script do fluxo (`/root/projetos/mcp/fluxo/fluxo.py`). Regras comuns: `/root/projetos/mcp/fluxo/modelos/REGRAS-DO-FLUXO.md`.

| Papel | Quem |
| --- | --- |
| CP (quem pediu e recebe) | Claude Code |
| Autor do código | LE e SA ({autor}) |
| {papel} (você) | {revisor}, sessão nova, sem contato com o autor |

Você confere o trabalho de outro agente. O relatório dele é alegação, não prova. Você **não corrige nada**: só verifica e relata.

## 1. Contexto

- Pedido original, com requisitos e critérios: `{pasta}/{brief_cp}`. Leia inteiro. É contra ele que você julga.
- Cópia congelada do código entregue, com o `.git`: `{copia}`. As mudanças podem não estar commitadas (`git -C {copia} status` e `git -C {copia} diff HEAD`).
- Manifesto SHA-256 da cópia: `{qa_dir}/copia-antes.sha256`.
- Textos do autor em `{pasta}`: `BRIEF-SA-{n}*.md`, `BRIEF-LE-{n}-*.md`, `RELATORIO-SA-{n}*.json`, `RELATORIO-LE-{n}*.json`{extra_contexto}. Leia **só depois** de formar a sua opinião (passo 7 do bloco 6). Eles mostram a interpretação do autor, não o pedido.{reteste}

## 2. Objetivo e escopo

Dizer, com evidência própria, se a versão congelada atende cada requisito do pedido original e se tem defeitos. Fora do escopo: corrigir, refatorar, sugerir requisito novo ou julgar contra a interpretação do LE.

## 3. Requisitos e prioridades

1. **Versão revisada registrada** antes de qualquer teste (passo 1 do bloco 6).
2. **Cada requisito do pedido** conferido contra o código da cópia e contra execução real. Requisito sem execução real fica como não verificado.
3. **Testes adversariais próprios**, além dos do autor: entradas de borda, erros, concorrência, segurança e todo caso que o pedido destaque. Pelo menos um caso por requisito obrigatório.
4. **Qualidade dos testes do autor**, para cada requisito obrigatório:
   - existe teste ligado ao critério;
   - as asserções conferem o resultado pedido (não só "não deu erro");
   - o teste falharia se a regra estivesse errada: prove em pelo menos um requisito, quebrando a regra numa cópia temporária em `{qa_dir}/{prefixo}-tmp-*` e rodando o teste;
   - nenhum teste foi enfraquecido: compare os testes com o `HEAD` (`git -C {copia} diff HEAD --stat`) e com `{pasta}/le{n}-sa-testes-antes*.sha256`, quando existir. Teste removido, desativado, ignorado ou afrouxado sem aprovação prévia do LE registrada é achado **P1**.
5. **Diff inteiro lido**, com atenção a mudanças fora do pedido, a escrita fora das pastas permitidas e a riscos de segurança.
6. **Compatibilidade.** Se o pedido citar outro sistema, exercite a entrega como esse sistema faz.
7. **Revisores especializados.** Se o pedido tiver a tabela "Revisores especializados" com algum item exigido:
   - performance: meça no ambiente indicado, com a métrica e o limite do pedido; registre comando, condições e valores;
   - segurança e acessibilidade: confira os critérios do pedido, com caso, esperado e obtido;
   - crítico visual independente, quando obrigatório, recebe as capturas sem o código ou o parecer do autor. O QA geral também relata problemas de acabamento que observar diretamente. Identifique o que cada um conferiu.
8. **Estética e usabilidade.** Para entregas com interface, examine telas reais em tamanhos representativos. Mesmo sem bugs, avalie hierarquia, legibilidade, contraste, espaçamento, alinhamento e consistência. Em cada achado estético, inclua `categoria` igual a `estetica`, `captura`, `onde`, `evidencia`, `impacto`, `correcao`, `reteste` e `severidade`. Dê uma orientação que o programador possa executar. Marque preferências opcionais como P3. Só bloqueie por impacto demonstrável ou requisito não atendido. Sem imagem, declare o aspecto visual não avaliado. Não deduza comportamento interativo de uma captura. Após o ajuste, compare os mesmos estados e dimensões.

## 4. Restrições e ambiente

- Use o build e o ambiente descritos no pedido, **apontando para a cópia** `{copia}` (nunca para o repositório real). Projeto Java: confira Java 25 (bytecode 69).
- Servidor compartilhado com outros fluxos: um build por vez e com pouca memória, como o pedido indica.
- **Escreva somente em `{qa_dir}`**: arquivos `{prefixo}-*`, temporários em `{prefixo}-tmp-*` e o relatório. O build da cópia pode criar `target/` e `dist/` dentro dela.
- **Proibido:** alterar o repositório real, o projeto wiki ou qualquer outro projeto; alterar `/root/.memoria`, `/root/.claude`, `/root/.codex`, `/root/.gemini`; executar `claude`, `codex` ou `gemini` reais pelos testes; alterar arquivo da cópia que esteja no manifesto; `git commit`, `git tag` ou `git push`.
- Se a cópia não bater com o manifesto ao fim da revisão, o relatório é anulado.

## 5. Autonomia e lacunas

- Você escolhe livremente os testes e as ferramentas.
- O que não puder verificar vai para `limites`, com o motivo. Nunca registre resultado que você não obteve.
- Não simule revisor, subagente ou ferramenta indisponível.
- Critério ambíguo no pedido: registre a ambiguidade em `limites`, julgue pela leitura mais literal e diga qual foi.
- Sem condições de executar, ou requisito obrigatório impossível de verificar: `verdict: "blocked"`.

## 6. Execução e validação

1. **Registre a versão.** Rode `git -C {copia} rev-parse HEAD`, `git -C {copia} status --porcelain` e `sha256sum {qa_dir}/copia-antes.sha256`. Guarde os valores para o campo `versao_revisada`.
2. **Leia o pedido** `{pasta}/{brief_cp}` e liste os requisitos e critérios com os ids dele.
3. **Leia o diff inteiro** e os arquivos novos da cópia.
4. **Rode o build** da cópia e os testes do autor.
5. **Exercite a entrega de verdade**, com os seus testes adversariais, sempre em pastas e homes temporárias dentro de `{qa_dir}`.
6. **Avalie os testes do autor** (item 4 do bloco 3) e faça as revisões especializadas exigidas (item 7).
7. **Só então** leia os textos do autor{e_do_qa1} e compare com o que você encontrou. Diferença entre o pedido e o `BRIEF-SA` que tenha mudado o resultado é achado.
8. **Em reteste:** antes de ler as respostas do autor, repita a reprodução de cada achado anterior. Depois leia as respostas em `RELATORIO-SA-{n}-*.json` (`respostas_aos_achados`). Para cada achado anterior, registre `corrigido`, `nao_corrigido`, `contestacao_aceita` ou `contestacao_recusada`, com evidência. Mantenha o mesmo `id` do achado; achado novo continua a numeração (não reutilize id). Procure regressões e revise a entrega inteira de novo.
9. **Grave o relatório** e termine sem pedir confirmação.

## 7. Critérios de conclusão

| `verdict` | `estado` | Quando |
| --- | --- | --- |
| `pass` | `ENTREGAR` | Todos os requisitos obrigatórios confirmados por execução sua; nenhum achado P0, P1 ou P2. |
| `concerns` | `CORRIGIR` | Requisitos obrigatórios atendidos, mas há achado P2. |
| `fail` | `CORRIGIR` | Requisito obrigatório não atendido, ou achado P0 ou P1. |
| `blocked` | `PENDENTE` | Não foi possível executar, ou requisito obrigatório ou revisão especializada exigida ficou sem verificação. |

Severidade: **P0** quebra crítica ou risco explorável; **P1** defeito provável em uso normal; **P2** caso de borda com efeito real; **P3** menor. Achado P3 não impede `pass`. Build verde sozinho não aprova. Registre o parecer em `revisoes_especializadas`. Se uma revisão obrigatória faltar, marque `blocked`.

## 8. Entregáveis e evidências

Grave `{qa_dir}/{relatorio}` neste formato. Todo achado precisa de reprodução que outra pessoa consiga repetir.

```json
{{
  "verdict": "pass | concerns | fail | blocked",
  "estado": "ENTREGAR | CORRIGIR | PENDENTE",
  "papel": "{papel}",
  "ciclo": "CP-{id}",
  "modelo_efetivamente_usado": "...",
  "versao_revisada": {{
    "copia": "{copia}",
    "head": "saída de git rev-parse HEAD",
    "alteracoes_nao_commitadas": 0,
    "manifesto": "{qa_dir}/copia-antes.sha256",
    "manifesto_sha256": "hash do arquivo de manifesto"
  }},
  "criterios": [
    {{
      "id": "id do pedido",
      "atendido": true,
      "resultado": "aprovado | corrigir | nao_verificado",
      "evidencia": "resumo em uma frase",
      "evidencias": [ {{ "tipo": "codigo | teste | comando", "ref": "arquivo:linha, teste ou comando", "resultado": "saída ou valor observado" }} ]
    }}
  ],
  "build": {{ "comando": "...", "resultado": "...", "testes": "N rodados, F falhas, I ignorados" }},
  "testes_adversariais": [ {{ "caso": "...", "criterio": "id", "esperado": "...", "obtido": "...", "passou": true }} ],
  "qualidade_dos_testes": [
    {{ "criterio": "id", "testes": ["Classe#metodo"], "assercoes_conferem_o_resultado": true, "falharia_com_a_regra_errada": "sim (provado) | sim (por leitura) | nao", "prova": "o que foi quebrado e o que o teste mostrou", "observacao": "..." }}
  ],
  "testes_enfraquecidos": [ {{ "arquivo": "...", "o_que_mudou": "...", "aprovacao_do_le_registrada": false }} ],
  "revisoes_especializadas": [
    {{ "tipo": "visual | performance | seguranca | acessibilidade", "exigida": true, "resultado": "aprovada | reprovada | nao_executada", "condicoes": "...", "evidencia": "..." }}
  ],
  "achados": [
    {{
      "id": "{papel}-{n}-A1",
      "severidade": "P0|P1|P2|P3",
      "arquivo": "caminho:linha",
      "criterio": "id do pedido ou 'fora do pedido'",
      "problema": "...",
      "reproducao": "comandos e entradas, em ordem",
      "esperado": "...",
      "obtido": "...",
      "evidencia": "saída, log ou arquivo em {qa_dir}",
      "sugestao": "..."
    }}
  ],
  "reteste_dos_achados": [ {{ "id": "id do achado anterior", "situacao": "corrigido | nao_corrigido | contestacao_aceita | contestacao_recusada", "evidencia": "..." }} ],
  "comparacao_com_o_autor": "...",
  "limites": ["..."]
}}
```

Listas sem itens ficam vazias (`[]`). `reteste_dos_achados` só é preenchido em reteste.
