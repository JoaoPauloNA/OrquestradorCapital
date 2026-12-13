# Orquestrador Capital

**Versão local 0.5.0** · Servidor MCP em Rust com 17 ferramentas via stdio e painel local. Codex e Claude Code podem trabalhar na mesma pasta de fluxo. O CP decide a arquitetura e a linguagem junto com você. O MCP pode executar uma tarefa textual por autorização do CP ou registrar a reserva de uma execução externa iniciada pelo cliente.

## Compilar e testar

Use Rust estável com Cargo e Git. Esta versão usa APIs Unix para travas e acesso aos arquivos. O ambiente testado é macOS em Apple Silicon. Execute na raiz do projeto.

```sh
cargo test --locked
cargo build --release --locked
```

Para comparar as validações com o original, use Python 3 e Java 25 no PATH e execute `python3 tests/paridade.py /caminho/orquestrador-0.3.0.jar`. A comparação usa pastas temporárias e uma CLI agy de teste. O servidor Rust roda sem Python e sem Java.

## Conectar os clientes

Escolha uma pasta de fluxo fora do repositório que será congelado. Assim, atualizar o estado do fluxo não altera o conteúdo da entrega. O exemplo usa a pasta atual como única raiz Git permitida. Ajuste RAIZ para o repositório ou diretório de projetos que deseja revisar.

```sh
BIN="$PWD/target/release/orquestrador"
PERFIL="$PWD/exemplos/papeis.toml"
FLUXO="$HOME/OrquestradorCapital/fluxo"
RAIZ="$PWD"
mkdir -p "$FLUXO"
"$BIN" --versao
codex mcp add orquestrador -- "$BIN" --pasta "$FLUXO" --raiz-repositorios "$RAIZ" --perfil-padrao "$PERFIL"
claude mcp add --scope local orquestrador -- "$BIN" --pasta "$FLUXO" --raiz-repositorios "$RAIZ" --perfil-padrao "$PERFIL"
codex mcp get orquestrador
claude mcp get orquestrador
```

O Codex registra o servidor para o usuário. O Claude Code com escopo local o registra para o projeto do diretório atual. Se o comando claude não estiver no PATH, use o caminho absoluto do executável para o registro. Para validar as CLIs dos papéis, elas também precisam estar no PATH do processo servidor.

Abra uma sessão nova e peça ao cliente para chamar `perfil_ler`, `perfil_validar` e `fluxo_estado`. Um erro de CLI ausente na validação do perfil pode ocorrer mesmo com a conexão MCP funcionando.

Para remover os registros, use `codex mcp remove orquestrador` e `claude mcp remove --scope local orquestrador` no mesmo projeto. Os arquivos do fluxo permanecem no disco.

### Conferir os modelos via MCP

Por padrão, `perfil_validar` consulta o catálogo das CLIs configuradas sem enviar uma tarefa aos modelos. Se um catálogo confirmado omitir o modelo ou um esforço anunciado for incompatível, o perfil fica inválido. A configuração manual continua disponível quando a CLI está instalada e a descoberta não consegue confirmar as opções. Confira os avisos e o campo `modelos` por papel.

Para testar a conta, chame `perfil_validar` com `{"testar_acesso":"LE"}` ou `{"testar_acesso":"QA1"}`. Cada solicitação válida envia uma mensagem fixa curta ao papel escolhido via Codex ou Claude e **pode consumir cota do provedor**. A mensagem não inclui arquivos nem briefs. O teste usa o esforço do perfil ou `medium` quando omitido. SA em modo subagente usa LE. Um erro de configuração do perfil impede o teste. O campo `acesso` informa `nao_testado`, `confirmado` ou `falhou`. Uma confirmação vale para aquela execução e não é gravada no perfil. O teste não cria uma reserva.

## Delegação pelo MCP

Use uma pasta de fluxo por projeto. Mantenha o painel e os clientes na mesma versão, com os mesmos argumentos de pasta e perfil. Para executar, configure um candidato Codex ou Claude com esforço explícito. O motor usa o perfil salvo no painel quando existe, ou o TOML efetivo. Os validadores de brief e as cotas de reserva leem o TOML. Use **Aplicar papeis.toml** para sincronizar. Feche processos antigos antes de trocar de versão.

1. Prepare o brief, sem credenciais. Use `agente_preparar` com `{"ciclo":"1","papel":"SA","brief":"BRIEF-SA-1.md","correlacao":"tarefa-1","adaptativo":true}`. O servidor confere o documento, o perfil e o orçamento. Revise o arquivo, o hash, o candidato e o motivo da seleção. A prévia expira em cinco minutos e vale na sessão de origem.
2. Após autorização do CP, chame `agente_executar` com `{"confirmacao":"TOKEN_DA_PREVIA","autorizado_cp":true}`. A declaração do CP é responsabilidade do cliente. Não há autenticação separada da pessoa que aprovou. O motor recusa mudança de perfil ou de conteúdo, reserva o ciclo e envia o texto integral do brief de até 64 KiB ao provedor. A chamada pode consumir cota. O processo trabalha em diretório temporário sem ferramentas de edição. A resposta é uma proposta para revisão. O cliente decide o que aplicar, executar e repassar à próxima etapa.
3. Consulte `agente_consultar` com `{"correlacao":"tarefa-1"}`, inclusive por outro cliente. Para cancelar, use `agente_cancelar` com a mesma correlação. Repetir uma confirmação já aceita recupera a execução registrada. O encerramento normal da sessão de origem pede o cancelamento das tarefas em andamento. Aguarde a conclusão antes de encerrar o cliente.
4. A execução libera sua própria reserva. Não combine esse caminho com `delegado_reservar` e `delegado_liberar`, destinados a agentes externos. Após morte do processo, a próxima consulta de estado ou operação de delegação recupera a reserva gerenciada e marca o trabalho inacabado como interrompido. Um subprocesso pode sobreviver a uma morte forçada. Verifique o resultado antes de autorizar outra tentativa com nova correlação. O MCP nunca repete a inferência automaticamente.

### Custos, avaliação e seleção

Em **Limites**, configure `orcamento_tokens` e `orcamento_centavos_usd`. Zero ou campo ausente desativa cada teto. O controle soma o histórico da pasta nas execuções textuais do painel e do MCP. Não inclui chamadas externas, testes de acesso ou reservas manuais. Com teto ativo, só uma tarefa é admitida por vez. O motor bloqueia novas chamadas quando o consumo atinge o teto ou uma execução concluída não informou a métrica necessária. A cobrança da última tarefa pode ultrapassar o saldo. Os números dependem do que a CLI informa, inclusive em falhas e cancelamentos.

Veja `projeto_metricas` ou a página de métricas, atualizada a cada cinco segundos enquanto visível. Entrada mais saída compõem o consumo. Cache é detalhado separadamente e já está incluído na entrada das novas execuções. No Claude, a partir de 0.4.0, o motor soma a [entrada sem cache, a criação e a leitura do cache](https://platform.claude.com/docs/en/build-with-claude/prompt-caching). Registros de versões anteriores preservam os valores originais.

Avalie uma execução concluída no detalhe do histórico. Mudar a avaliação substitui a anterior. Somente a prévia MCP com `adaptativo: true` usa o histórico para selecionar. Ela preserva candidatos fixados e compara candidatos elegíveis do mesmo papel por aprovação, conclusão, custo e duração. Exige pelo menos duas observações por métrica histórica. Usa prioridade e ordem da lista no desempate. Não altera os pesos salvos nem treina modelos. A prévia padrão mantém as regras do perfil.

## Qualidade até o aceite

Abra **Qualidade** no painel. Registre a mesma tarefa uma vez em **Direto** e outra em **Orquestrado**, com o mesmo escopo, modelo de autoria, critérios, tamanhos de tela e exigência de revisão. A unidade de comparação é a entrega completa. No MCP, use `qualidade_registrar` e `qualidade_listar`. Reenviar a combinação de tarefa e modo substitui o registro. Uma execução só pode ser vinculada a uma entrega.

- A nota é a média simples das dimensões avaliadas, de 0 a 10. Funcional é obrigatória. Use estética e usabilidade quando aplicáveis. Se os critérios diferirem, não compare as médias. Registre em observações o responsável pelo aceite e a evidência.
- Vincule os IDs de todas as rodadas do agente, inclusive QA, correções e retestes. Em tokens externos informe apenas o que ainda não foi contado. A parcela de retrabalho já faz parte do total. Inclua o tempo e os pedidos de ajuste do usuário. Deixe em branco medições desconhecidas. Um zero declara ausência medida.
- Pontos por mil tokens é a média multiplicada por mil e dividida pelo consumo total conhecido e positivo, para entregas aceitas. Compare o retrabalho e o tempo humano em paralelo. A medida não converte minutos em tokens nem presume economia.
- Para verificar qualidade visual, crie a pasta `capturas` no fluxo. Selecione de uma a três imagens PNG estáticas de até 4 MiB, 4 milhões de pixels e 4096 pixels por lado. Use nomes simples, sem caminho. Retire dados privados antes de anexar. O MCP não fotografa a tela automaticamente. A prévia vincula os hashes das imagens. A confirmação envia os pixels reprocessados e o brief à CLI indicada. O histórico de evidências guarda os nomes e hashes. A resposta do modelo pode mencionar informações da tela.

Exemplo de argumentos para `agente_preparar` em uma revisão independente

```json
{"ciclo":"2","papel":"QA1","brief":"BRIEF-QA1-2.md","correlacao":"qa-cartao-2","capturas":["mobile.png","desktop.png"]}
```

O QA deve indicar região, evidência, impacto, ajuste e reteste. Diferencie sugestões de acabamento P3 de problemas que impedem o aceite. Uma captura não confirma o resultado de um clique. Sem evidência, registre a lacuna. Após uma correção, capture novamente nas mesmas condições. O CP escolhe quais sugestões aplicar.

## Regressão local

A suíte de Rust cobre a comparação, os vínculos de execução, a integridade da captura, a autorização e a recuperação de tarefas. `python3 tests/presets_painel.py` exercita o navegador isolado. O arquivo `.github/workflows/ci.yml` define a mesma rotina básica para quando o projeto estiver num repositório no GitHub. As sondas que dependem de CLIs e contas locais ficam fora da CI.

## Painel local

Abra o endereço `http://127.0.0.1:…` impresso por este comando.

```sh
"$BIN" painel --pasta "$FLUXO" --perfil-padrao "$PERFIL"
```

O painel usa uma porta livre. Acrescente `--porta 8765` se precisar de uma porta fixa. Encerre com Ctrl+C. O comando MCP de cada cliente continua usando stdio.

1. Configure candidatos para cada papel. Cada candidato combina CLI, modelo e esforço. Esforço vazio omite a chave local e mantém a herança quando houver perfil base.
2. Escolha distribuição ponderada ou prioridade. Na distribuição, os pesos somam 100% e a prévia sorteia dentro das faixas. Pela prioridade, o menor número é preferido. Entre candidatos com a mesma prioridade, o menor custo relativo informado vence se todos tiverem custo conhecido. Em empate ou com custo desconhecido, vale a ordem da lista. Fixar um candidato substitui essas regras. Se a escolha ficar indisponível, a prévia informa o motivo e mantém o candidato selecionado na configuração.
3. Use **Salvar perfil** para guardar a configuração em `.orquestrador/painel.sqlite3`, dentro da pasta do fluxo. Use **Aplicar papeis.toml** para confirmar candidatos e publicar `papeis.toml`. A aplicação preserva as chaves externas e guarda cópia da versão anterior em `.orquestrador/papeis.backup.*.toml` quando houver alterações. Desativar QA2 atualiza `[QA2].ativo`. Nos demais papéis, a ativação controla quais candidatos o painel publica e mantém as seções que já existem.

### Acesso privado com Proxmox

O Mac mantém o processo, os arquivos e as credenciais. Para acessar a partir de outro computador, inicie o painel no Mac com `--porta 8765`. No computador do navegador, use [scripts/painel-privado.sh](scripts/painel-privado.sh) com aliases SSH já configurados e chaves de host verificadas. O segundo argumento opcional é o alias de um contêiner LXC que já aceite conexões SSH e alcance o Mac.

```sh
scripts/painel-privado.sh meu-mac meu-lxc
```

Abra `http://127.0.0.1:8765` enquanto o túnel estiver ativo. Para outra porta, use o mesmo número em `ORQUESTRADOR_PORTA` e `--porta`. Ctrl+C encerra o túnel. O script não instala serviços no Proxmox nem modifica SSH ou firewall. Use somente um computador de confiança para abrir o túnel, pois processos locais podem acessar o painel.

### Presets por coordenador

**Você e o CP decidem juntos a arquitetura e a linguagem de programação.** O CP registra a decisão no bloco 4 do BRIEF-CP. O LE a repassa ao programador no BRIEF-SA. A equipe pode sugerir mudanças e aguarda a decisão de vocês antes de implementá-las. A regra vale nos dois presets.

Em **Papéis**, escolha o preset conforme o cliente que coordena o projeto. A escolha é manual e vale para o perfil em edição.

| Coordenador (CP) | Programador (SA) | Revisão (QA1) |
| --- | --- | --- |
| Codex | Claude Sonnet | GPT-6.2 Sol |
| Claude Code | GPT-6.2 Sol | Claude Sonnet |

A liderança de execução (LE) usa o mesmo modelo do programador para manter a configuração compatível com o modo `subagente-do-LE`. Você pode revisar o modelo do CP separadamente. Use **Salvar perfil** para persistir a escolha no painel. Para publicá-la no fluxo, clique em **Aplicar papeis.toml** e confirme em **Gravar papeis.toml**. A troca de preset não inicia uma tarefa.

### Descoberta dos modelos

O catálogo consulta somente fontes das CLIs locais. Custo relativo é um número definido pelo usuário e fica desconhecido quando o campo estiver em branco. A listagem de modelos não confirma o acesso da conta. Quando uma fonte não puder verificar modelos ou esforços, o painel permite configuração manual com indicação explícita. O painel escuta somente em loopback, com validação de Host, Origin e token CSRF. Uma pasta do fluxo aceita um painel aberto por vez.

Para consultar o catálogo do Claude, disponibilize Node.js e o Claude Agent SDK TypeScript oficial. O painel procura o SDK instalado no diretório local abaixo, além do diretório global do npm. Se o executável `claude` estiver em `~/.local/bin` fora do `PATH`, o painel também procura nesse diretório. Sem o SDK, o catálogo oferece os aliases do Claude como opções manuais.

```sh
npm install --prefix "$HOME/.local/share/orquestrador" --no-audit --no-fund --ignore-scripts --omit=optional --omit=peer --save-exact @anthropic-ai/claude-agent-sdk@0.3.346
```

### Execução textual

1. Salve um perfil com candidatos Codex ou Claude Code que tenham modelo e esforço explícitos, ou use os candidatos já definidos para o fluxo. O catálogo também lista AGY.
2. Em **Executar tarefa**, escolha o papel e, se desejar, um candidato. A prévia usa o perfil salvo ou o perfil efetivo do fluxo. A fixação vale tanto para a seleção automática quanto para uma escolha explícita. Se a seleção não estiver disponível, escolha outro candidato permitido ou atualize o perfil.
3. Escreva a tarefa e confira a CLI, o modelo e o esforço exibidos antes de confirmar. A confirmação vale por cinco minutos. Reenviar a mesma confirmação devolve a execução já registrada. O provedor pode consumir cota ou cobrar pela chamada.
4. Acompanhe o estado e solicite o cancelamento pelo painel. O histórico em `.orquestrador/painel.sqlite3` guarda o candidato, os horários, a duração, a resposta final e as métricas que a CLI informar. Custo real em USD e custo relativo do perfil têm origens distintas. A tarefa enviada não é gravada pelo painel. A resposta do provedor pode reproduzir partes dela.

A execução textual aceita até 64 KiB de texto, usa uma pasta de trabalho temporária e envia o texto à CLI selecionada. O adaptador inicia a CLI com restrições de ferramentas e de sessão. No macOS, também bloqueia a escrita na pasta do fluxo por meio do sandbox do sistema. Use a autenticação local da CLI. O catálogo não verifica a autorização da sua conta para cada modelo.

`delegados_simultaneos` limita as execuções em andamento do painel, até 16. `reserva_prazo_segundos` define o prazo de execução, limitado a uma hora. Uma configuração de zero também usa uma hora no painel. Execuções textuais são avulsas, sem ciclo ou brief, e usam contadores próprios. As reservas e cotas por ciclo continuam no MCP.

Ctrl+C e SIGTERM solicitam o encerramento das execuções em andamento. Após encerramento abrupto, o painel marca as execuções em andamento como interrompidas no próximo início. Uma finalização forçada do processo do painel pode deixar um subprocesso ainda em andamento.

## Operação

- O [perfil de exemplo](exemplos/papeis.toml) usa Sol no LE, SA como subagente, Claude no QA1 e QA2 desativado. Edite apenas os campos desejados em `papeis.toml` dentro da pasta do fluxo para sobrescrever o perfil base.
- Copie um [modelo](modelos/) para o fluxo, por exemplo `BRIEF-CP-12-importacao.md`. Preencha os campos e ajuste os caminhos de exemplo. As referências a fluxo.py e a diretórios Linux pertencem aos modelos originais. O ZIP não inclui esse script.
- Use `brief_validar` e, para BRIEF-CP, `revisores_exigidos` antes de delegar. Um brief inválido deixa a revisão em `PENDENTE`. Toda reserva nova valida o arquivo e o contrato antes de consumir cota. LE também exige os revisores obrigatórios configurados. Uma correlação já aceita recupera a reserva original sem nova cobrança. Chame `delegado_reservar` com ciclo, papel, nome do brief e uma correlação única. Reutilize a mesma correlação ao repetir a mesma chamada. Libere com `delegado_liberar` e um motivo.
- No macOS, os caminhos de sistema `/var`, `/tmp` e `/etc` equivalem aos respectivos caminhos em `/private`. O repositório continua limitado à raiz configurada e links simbólicos internos são recusados.
- Valide os relatórios com `relatorio_validar`. Use `entrega_congelar` para registrar hashes SHA-256, HEAD e estado Git. A captura é um manifesto. Para detectar alterações, rode `entrega_verificar` no mesmo ciclo.
- O JAR usa cinco rodadas QA1 por padrão. O texto de REGRAS-DO-FLUXO.md recomenda três. Para aplicar três, declare `rodadas_qa1 = 3` na seção `[limites]` do perfil.
- Para migrar, teste em uma cópia do fluxo com o JAR parado. Preserve a pasta oculta `.orquestrador` junto aos briefs e relatórios.

## Limites desta versão

O servidor incorpora os modelos. Para usar outro diretório, acrescente `--modelos /caminho/absoluto` aos comandos de registro. Os comandos de instalação e remoção são os dos clientes.

Use repositórios com diretório .git local. A captura recusa worktrees com .git em arquivo, objetos externos via alternates, links simbólicos nos metadados e configurações Git com include ou filter. Ela lê o conteúdo duas vezes para detectar alterações durante a captura. Em repositórios grandes, evite congelar enquanto uma compilação altera arquivos não ignorados.

## Origem

O [catálogo atual](referencia/tools.json) amplia as dez ferramentas originais do JAR 0.3.0 com sete ferramentas locais. Os oito arquivos em modelos vieram do mesmo ZIP, com contrato 1. SHA-256 de orquestrador-0.3.0.zip é `c8abceebc92f4025cfe2e02cc281dd744940b02ef377c777f647318581c99b1e`.

## Medições históricas da 0.3.0

No macOS arm64, o Claude Code 2.1.345 indicou conexão via stdio e o Codex CLI 0.177.3 listou as dez ferramentas e chamou `fluxo_estado` pelo app-server. Os registros ficaram em diretórios temporários. Em outro teste o Java criou uma reserva, o Rust a liberou, oito processos Rust disputaram o mesmo ciclo e o Java leu uma única reserva ativa.

A medição de inicialização começou antes de criar o processo e terminou ao receber as dez ferramentas após initialize, notifications/initialized e tools/list. Com o mesmo perfil e diretório de modelos, cada rodada descartou o primeiro processo de cada implementação e usou a mediana dos cinco seguintes. A primeira rodada mediu 11 ms em Rust e 1.128 ms no JAR. Na rodada final foram 32 ms e 4.633 ms, respectivamente. Os tempos variaram entre rodadas e medem apenas a inicialização e a descoberta de ferramentas.
