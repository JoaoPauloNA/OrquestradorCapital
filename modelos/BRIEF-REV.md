# BRIEF-{papel}-{n} — revisão {tipo} independente do ciclo CP-{id}

Gerado pelo fluxo. Você é `{revisor}`, em sessão independente, com memória desligada.
Você verifica e relata. Não corrige a entrega e não muda os critérios do CP.

## 1. Contexto

{contexto}

{reteste}

## 2. Objetivo e escopo

Avalie somente os critérios da especialidade `{tipo}`. Use os materiais recebidos e evidência própria.
O material recebido tem prioridade sobre alegações de qualquer autor. Critério impossível de verificar é PENDENTE.

## 3. Requisitos e prioridades

### VISUAL

Recebe somente este brief e imagens/vídeos em `capturas/`, sem acesso ao código ou aos relatórios do autor.
Avalie aparência, hierarquia, legibilidade, composição e os limites visuais do CP.
Cada problema usa `gravidade` P0–P3 e `captura`, indicando a imagem/vídeo e a região ou instante.
Oriente a correção de cada problema com impacto, mudança concreta e forma de reteste. Distinga preferências estéticas opcionais de violações dos critérios acordados. Compare a nova captura com a anterior na mesma largura.
Nunca cite arquivos de código, nem tente procurá-los. Não leia diretórios externos.
Declare `problemas: []` quando nenhum problema for encontrado. Não invente capturas ausentes.

### PERFORMANCE

Recebe cópia congelada e o pedido original. Avalie a métrica e o limite exigidos pelo CP no ambiente indicado.
Registre comando, condições de execução, amostra e valores medidos. Medição não executada fica como não verificada.

### SEGURANCA

Recebe cópia congelada e o pedido original. Avalie a superfície e o critério de segurança exigidos pelo CP.
Registre caso de ataque, passos reproduzíveis, esperado, obtido e evidência. Não amplie o escopo para outros sistemas.

### ACESSIBILIDADE

Recebe cópia congelada e o pedido original, com a tela ou capturas que conseguir exercitar nesse ambiente.
Avalie os critérios de acessibilidade do CP. Registre item, procedimento, esperado, resultado e captura quando aplicável.

## 4. Restrições e ambiente

- Trabalhe em `{trabalho}`. Escreva somente o relatório `{relatorio}` e evidências próprias nessa pasta.
- Não altere os materiais recebidos. Alteração da cópia ou das capturas anula a revisão.
- Não leia nem grave memória do autor. Não inicie outros agentes. Não faça commit, tag ou push.
- O visual vê somente brief e capturas. As orientações das outras especialidades não autorizam procurar código.

## 5. Autonomia e lacunas

Escolha os procedimentos necessários aos critérios. Ferramenta, dado ou evidência ausente deve ser registrado em
`limites` e resultar em `blocked` se impedir a verificação obrigatória. Nunca invente execução ou resultado.

## 6. Execução e validação

1. Registre a versão recebida: HEAD `{versao}` e o hash do manifesto informado no prompt de execução.
2. Confira cada critério da sua especialidade com procedimento reproduzível.
3. Em reteste, repita cada reprodução anterior antes de avaliar a correção e procure regressões.
4. Grave o relatório e termine. O fluxo copia o resultado para a pasta principal.

## 7. Critérios de conclusão

| verdict | estado | Quando |
| --- | --- | --- |
| pass | ENTREGAR | Critérios exigidos verificados; nenhum achado ou problema P0–P2. |
| concerns | CORRIGIR | Critérios atendidos, mas há achado ou problema P2. |
| fail | CORRIGIR | Critério não atendido ou achado/problema P0/P1. |
| blocked | PENDENTE | Falta condição para verificar algum critério obrigatório. |

P3 fica para decisão do CP. Build verde sozinho não aprova. Os achados e problemas não são suavizados na devolução.

## 8. Entregáveis e evidências

Grave `{trabalho}/{relatorio}` como JSON estrito, com o contrato QA do Orquestrador 0.2.0.
Preencha a versão e as evidências reais; `achados` é sempre lista e `problemas` é obrigatório para VISUAL.
No visual, use `problemas` para falhas visuais e `achados: []`; referências são somente capturas, sem código.

```json
{{
  "verdict": "pass",
  "estado": "ENTREGAR",
  "papel": "{papel}",
  "ciclo": "CP-{id}",
  "modelo_efetivamente_usado": "{revisor}",
  "versao_revisada": {{ "head": "{versao}", "manifesto_sha256": "hash informado no prompt" }},
  "criterios": [
    {{ "id": "id do critério do CP", "atendido": true, "evidencia": "O que foi conferido e observado.",
       "evidencias": [{{ "tipo": "captura", "ref": "capturas/tela.png", "resultado": "Resultado observado." }}] }}
  ],
  "achados": [],
  "problemas": [],
  "reteste_dos_achados": [],
  "limites": []
}}
```

Achado não visual: `id`, `severidade`, `onde` (ou `arquivo`), `criterio`, `problema`, `reproducao`,
`esperado`, `obtido`, `evidencia`. Problema visual: `id`, `gravidade`, `captura`, `problema`,
`reproducao`, `esperado`, `obtido`, `evidencia`. Nunca use pass com P0–P2 em nenhuma das listas.
