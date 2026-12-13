# BRIEF-SA-<N><SUFIXO> — <TITULO_CURTO>

<!-- Modelo do brief LE → SA. Salve como BRIEF-SA-<N>.md na pasta do fluxo (rodada de correção: use DEVOLUCAO-QA.md).
     O LE só preenche os <CAMPOS>. Os trechos marcados FIXO não são alterados nem removidos.
     Requisitos, critérios e restrições são COPIADOS do BRIEF-CP, sem resumir. Apague estes comentários antes de gravar. -->

## Contrato de delegação

| Campo | Valor |
| --- | --- |
| Projeto e tarefa | <PROJETO> — ciclo CP-<N> |
| Papel do destinatário | SA: implementa, testa e corrige o próprio trabalho. Não é QA. |
| Quem delega e recebe o retorno | LE (<LE_CLI> <LE_MODELO>) |
| Pedido original (vale em caso de divergência) | `<PASTA_DO_FLUXO>/<BRIEF_CP>` |
| Regras comuns | `/root/projetos/mcp/fluxo/modelos/REGRAS-DO-FLUXO.md` |
| Repositório e versão de partida | `<REPO>`, ramo `<RAMO>`, HEAD `<HEAD_INICIAL>`, `git status` inicial: <STATUS_INICIAL> |
| Responsabilidade sobre arquivos | ver "Escrita permitida" no bloco 4 |
| Dependências | <DEPENDENCIAS_OU_NENHUMA> |
| Entrega esperada | código e testes no repositório, sem commit, e `RELATORIO-SA-<N><SUFIXO>.json` |

## 1. Contexto

<CONTEXTO_CURTO>

Leia inteiros, nesta ordem: o pedido original `<PASTA_DO_FLUXO>/<BRIEF_CP>`; as regras comuns; <ARQUIVOS_DE_REFERENCIA>.

**FIXO.** Se este brief disser algo diferente do pedido original, vale o pedido original. Avise o LE da diferença antes de continuar.

## 2. Objetivo e escopo

- Objetivo: <OBJETIVO_COPIADO_DO_BRIEF_CP>
- Incluído: <ITENS_INCLUIDOS>
- Fora do escopo: <ITENS_EXCLUIDOS>

**FIXO.** Implemente somente o que está no escopo. Preserve o que já funciona e não faz parte da mudança. Não crie outros subagentes. Não chame QA1 nem QA2.

## 3. Requisitos e prioridades

<!-- Cole aqui a tabela do bloco 3 do BRIEF-CP, com os mesmos ids e o mesmo texto. -->

| Id | Requisito | Critério de aceitação (observável) | Como verificar | Obrigatório |
| --- | --- | --- | --- | --- |
| <R1> | <REQUISITO> | <CRITERIO> | <COMANDO_OU_TESTE> | sim |

Ordem de prioridade: <PRIORIDADE>

Pontos de atenção do LE (não mudam os critérios): <ATENCAO_DO_LE_OU_NENHUM>

## 4. Restrições e ambiente

- Arquitetura acordada entre o usuário e o CP — <ARQUITETURA_ACORDADA>
- Linguagem de programação acordada e build — <LINGUAGEM_E_BUILD>. Projeto Java usa **Java 25** (`maven.compiler.release` 25, bytecode 69; JDK em `<JAVA_HOME>`).
- Comando de build e testes, exato:
  ```text
  <COMANDO_DE_BUILD>
  ```
- Recursos: <LIMITES_DE_RECURSO>
- **Escrita permitida** (somente nestes caminhos):
  - `<REPO>`: código, testes e documentação do pedido;
  - `<PASTA_DO_FLUXO>`: `RELATORIO-SA-<N>*.json`, logs `le<N>-sa-*`, temporários `le<N>-tmp-*`;
  - <OUTRO_CAMINHO_OU_NENHUM>
- Somente leitura: <CAMINHOS_SOMENTE_LEITURA>

**FIXO — proibido:**

- alterar o projeto wiki ou qualquer projeto fora da lista acima;
- alterar `/root/.memoria`, `/root/.claude`, `/root/.codex`, `/root/.gemini`;
- `git commit`, `git tag`, `git push` e qualquer remoto;
- executar `claude`, `codex` ou `agy` reais pelos testes;
- escrever ou editar `BRIEF-QA*` e `RELATORIO-QA*`;
- alterar o código depois de entregar, sem pedido do LE (o QA revisa uma cópia congelada);
- <OUTRAS_PROIBICOES_OU_NENHUMA>

## 5. Autonomia e lacunas

- Você decide: <DECISOES_DELEGADAS>
- Escolha rotineira e reversível: decida e registre em `decisoes`.
- Lacuna que muda objetivo, escopo ou critério: pare a parte afetada e avise o LE. Não invente a resposta.
- Requisito inviável: implemente o possível, explique o restante e entregue com `verdict: "blocked"` e `estado: "PENDENTE"`.

## 6. Execução e validação

**FIXO.** Siga esta ordem.

1. **Testes primeiro.** Para cada requisito do bloco 3, escreva os testes a partir do critério, antes do código de produção. Cada teste precisa falhar se a regra estiver errada: nada de asserção vazia ou que passa sempre.
2. **Prove a ordem.** Rode os testes antes de implementar e guarde a saída com as falhas em `<PASTA_DO_FLUXO>/le<N>-sa-testes-vermelho<SUFIXO>.log`. Grave o SHA-256 de cada arquivo de teste em `<PASTA_DO_FLUXO>/le<N>-sa-testes-antes<SUFIXO>.sha256` (formato do `sha256sum`).
3. **Implemente.** Só depois dos passos 1 e 2.
4. **Não enfraqueça teste.** Vale para os testes novos e para os que já existiam no HEAD de partida. Remover asserção, afrouxar valor esperado, desativar ou apagar teste só com pedido ao LE **antes** da mudança, contendo arquivo, diff e motivo. Sem "aprovado" do LE, o teste fica como está. Acrescentar teste é livre.
5. **Rode e corrija.** Rode o build do bloco 4 até passar com todos os testes. Guarde o log final em `<PASTA_DO_FLUXO>/le<N>-sa-build<SUFIXO>.log`. Não entregue com teste falhando, ignorado ou desativado.
6. **Confira o escopo.** `git -C <REPO> status --porcelain` só mostra arquivos do pedido. Nenhum commit foi criado.
7. **Identifique a versão.** Registre no relatório: o `HEAD`; a saída de `git status --porcelain`; e o SHA-256 do manifesto gerado por:
   ```text
   cd <REPO> && git ls-files -co --exclude-standard -z | LC_ALL=C sort -z | xargs -0 -r sha256sum 2>/dev/null > <PASTA_DO_FLUXO>/le<N>-sa-manifesto<SUFIXO>.sha256
   sha256sum <PASTA_DO_FLUXO>/le<N>-sa-manifesto<SUFIXO>.sha256
   ```
8. **Entregue e pare.** Grave o relatório, avise o LE e não edite mais nada. Fique disponível: se o LE ou o QA devolver achados, é você quem corrige.

Você testa o próprio trabalho. Isso não é QA e não aprova a entrega: quem valida é o LE e quem revisa é o QA1.

Verificações específicas desta tarefa: <VERIFICACOES_ESPECIFICAS_OU_NENHUMA>

## 7. Critérios de conclusão

**FIXO.** Entregue com `verdict: "pass"` e `estado: "ENTREGAR"` somente se:

- todo requisito obrigatório tem teste, implementação e evidência;
- o build do bloco 4 passou com todos os testes, sem teste ignorado;
- existe a prova de testes antes do código (passo 2);
- nenhum teste foi enfraquecido sem aprovação prévia do LE;
- nada foi escrito fora do bloco 4 e não há commit;
- <CRITERIOS_ESPECIFICOS_DA_TAREFA>

Use `verdict: "blocked"` e `estado: "PENDENTE"` quando algo obrigatório não pôde ser feito ou verificado; diga o impedimento e o que falta. Não use `fail` para entregar trabalho com teste quebrado: corrija antes. "ENTREGAR" aqui significa "pronto para a validação do LE e para o QA1", não aprovação.

## 8. Entregáveis e evidências

- No repositório, sem commit: <ENTREGAVEIS_NO_REPO>
- Na pasta do fluxo: os logs dos passos 2, 5 e 7 e o relatório abaixo.

**FIXO.** Grave `<PASTA_DO_FLUXO>/RELATORIO-SA-<N><SUFIXO>.json` neste formato. Não invente valores: o que não foi executado vai para `limites`.

```json
{
  "verdict": "pass | fail | blocked",
  "estado": "ENTREGAR | CORRIGIR | PENDENTE",
  "papel": "SA",
  "ciclo": "CP-<N>",
  "rodada": 1,
  "modelo_efetivamente_usado": "...",
  "versao_entregue": {
    "repositorio": "<REPO>",
    "head": "hash do HEAD",
    "git_status": ["linhas de git status --porcelain"],
    "manifesto": "<PASTA_DO_FLUXO>/le<N>-sa-manifesto<SUFIXO>.sha256",
    "manifesto_sha256": "hash do arquivo de manifesto"
  },
  "testes_primeiro": {
    "log_vermelho": "<PASTA_DO_FLUXO>/le<N>-sa-testes-vermelho<SUFIXO>.log",
    "hashes_dos_testes": "<PASTA_DO_FLUXO>/le<N>-sa-testes-antes<SUFIXO>.sha256",
    "resultado_inicial": "o que falhou antes de implementar"
  },
  "mudancas_em_testes": [
    { "arquivo": "...", "o_que_mudou": "...", "motivo": "...", "aprovado_pelo_le_antes": true }
  ],
  "criterios": [
    {
      "id": "R1",
      "atendido": true,
      "evidencia": "resumo em uma frase",
      "evidencias": [ { "tipo": "teste | comando | arquivo", "ref": "Classe#metodo, comando ou caminho:linha", "resultado": "saída ou valor observado" } ]
    }
  ],
  "build": { "comando": "...", "resultado": "...", "log": "...", "testes": 0, "falhas": 0, "erros": 0, "ignorados": 0 },
  "arquivos_alterados": ["..."],
  "decisoes": ["..."],
  "escopo": { "escrita_so_nas_pastas_permitidas": true, "sem_commit": true },
  "limites": ["..."]
}
```
