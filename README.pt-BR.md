[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | **Português (Brasil)**

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Ícone do cozzle"></p>

# cozzle

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://api.scorecard.dev/projects/github.com/teamBuzzle/cozzle/badge" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://img.shields.io/github/downloads/teamBuzzle/cozzle/total?label=downloads" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

O cozzle é um ambiente de desenvolvimento agêntico (ADE, Agentic Development Environment): uma única janela nativa em que você e seus agentes de programação (Claude Code e Codex) compartilham terminais, um navegador, o histórico do Git e os arquivos. É desenvolvido pelo time Buzzle em Rust com [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Um agente marca um botão que transborda na página, corrige e confere; vários agentes mostram seu estado lado a lado; um pedido de permissão é respondido em um cartão"></p>

## Destaques

- **Os agentes usam o navegador que você vê.** Claude Code e Codex abrem páginas, clicam, preenchem formulários, leem o console e a rede e desenham caixas e rótulos na página, tudo na aba do navegador que está na sua frente.
- **Teste uma tarefa com vários agentes e compare.** Cada agente trabalha no próprio git worktree. **Testar com vários agentes…** coloca todos na mesma tarefa, **Comparar lado a lado** mostra os resultados em colunas e **Mesclar este e fechar os outros** fica com o melhor.
- **Feito para rodar vários agentes.** Divida a visualização em painéis. A aba de um agente que espera por você ganha um ponto amarelo, as abas mostram quantas notificações não lidas têm e **Pendentes** fica no topo das Notificações.
- **Responda a pedidos de permissão sem procurar o terminal.** Pedidos de permissão e perguntas do Claude Code, e pedidos de permissão do Qwen Code, GitHub Copilot CLI e OpenCode, aparecem em um cartão; clique em **Permitir**, **Negar** ou em uma opção, vá até a aba com **Ir para o terminal**, ou use os botões da notificação do sistema.
- **Passe código para um agente direto do editor.** **Corrigir com agente** em um problema e **Perguntar ao agente** em uma seleção enviam código só quando você clica, e uma alteração proposta só é aplicada quando você aprova.
- **As sessões voltam.** Reabra o cozzle e seus workspaces, abas, painéis e endereços do navegador voltam, e os agentes continuam de onde pararam. Saia com **Continuar em segundo plano** e os terminais continuam rodando.
- **Limites do plano e contexto na barra de status.** Limites de 5 horas e semanal e o contexto restante de cada agente em execução, lidos localmente da linha de status do Claude Code.
- **Nativo, local primeiro, MIT.** Rust + gpui, o motor de terminal Ghostty e a visualização web do sistema. Sem conta, sem servidor do cozzle, sem telemetria.

<table>
  <tr>
    <td><img src="assets/screenshots/main-window.png" alt="Terminal, árvore de arquivos e barra de status"></td>
    <td><img src="assets/screenshots/graph-tab.png" alt="Aba do grafo do Git"></td>
  </tr>
</table>

## Instalação

macOS (Apple silicon e Intel). Rode no terminal (recomendado):

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

Ele baixa a versão mais recente, confere com `SHA256SUMS.txt` e coloca o `cozzle.app` em `/Applications` (ou `~/Applications`). Quando sai uma versão nova, o cozzle mostra **Atualizar agora** (지금 업데이트) e se atualiza do mesmo jeito.

Com Homebrew:
```sh
brew install --cask teambuzzle/cozzle/cozzle
```

Você também pode baixar o `.dmg` em [Releases](https://github.com/teamBuzzle/cozzle/releases). O app não é assinado com um Apple Developer ID, então o macOS bloqueia a primeira abertura, e a partir do macOS 15 clicar com o botão direito → Abrir não resolve mais. O comando de instalação acima evita isso porque remove o atributo de quarentena do download. Com o `.dmg`, tente abrir o cozzle uma vez e depois vá em Ajustes do Sistema → Privacidade e Segurança e clique em **Abrir Mesmo Assim**, ou rode `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

Linux (x86_64 e aarch64; glibc 2.39 ou mais recente, como Ubuntu 24.04, com WebKitGTK 4.1): o mesmo comando coloca `cozzle` e `cozzle-cli` em `~/.local/bin` e uma entrada de menu em `~/.local/share/applications`. Para atualizar, rode-o de novo; **Atualizar Agora** no cartão de atualização também substitui os dois arquivos no lugar.

Windows (x86_64): baixe `cozzle-<versão>-windows-x86_64.zip` em [Releases](https://github.com/teamBuzzle/cozzle/releases), descompacte e rode `cozzle.exe`. Os binários não têm assinatura de código, então o SmartScreen pode avisar na primeira execução (Mais informações → Executar assim mesmo).

## Recursos

Cada recurso está aqui em uma linha. Comandos, opções e nomes de configurações ficam na [wiki](docs/wiki/Home.md).

**Workspaces, abas e painéis** ([detalhes](docs/wiki/Workspaces-and-Tabs.md))
- Abra várias pastas de projeto como workspaces, cada um com as próprias abas.
- **Abrir Pasta Remota…** abre `usuario@host:/caminho` pelo `ssh` do sistema: terminais e agentes rodam nesse host e se reconectam após reiniciar; os painéis de arquivos, busca e controle de código e o editor trabalham no servidor pela mesma conexão ([detalhes](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Abrir Pasta Remota…** abre `usuario@host:/caminho` pelo `ssh` do sistema: terminais e agentes rodam nesse host e se reconectam após reiniciar (os painéis de arquivos e Git são somente para pastas locais) ([detalhes](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Novo agente em contêiner** roda Claude Code ou Codex em `docker` ou `podman` vendo só a pasta do espaço de trabalho: sem pasta pessoal, chaves SSH ou outros repositórios, sem capabilities, e o login fica em um volume ([detalhes](docs/wiki/Agent-Containers.md)).
- Quatro tipos de aba: terminal, navegador, grafo do Git e editor de arquivos.
- Divida a visualização em painéis, cada um com a própria barra de abas; arraste uma aba até a borda de um painel para dividir ali e arraste uma divisória para redimensionar.
- Renomeie, reordene, duplique e feche abas; o ícone da aba mostra o programa ou a página que está nela.
- **Copiar ID da aba** no menu de contexto de uma aba ou na paleta de comandos copia o número que os agentes usam, para você dizer "controle a aba 7"; a dica da aba também mostra.
- A paleta de comandos executa qualquer ação pelo nome.
- Segure `⌘` por alguns segundos para ver os atalhos nos botões e nas abas.
- Redimensione ou oculte a barra lateral esquerda e o painel direito.
- Restauração de sessão: reabra o cozzle e seus workspaces, abas, painéis, endereços do navegador e arquivos abertos voltam.
- As animações são desligadas quando o ajuste "Reduzir movimento" do sistema está ativado.

**Agentes em paralelo** ([detalhes](docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent))
- Um git worktree por agente: inicie Claude Code, Codex ou um terminal no próprio worktree e branch pelo menu de contexto de um repositório.
- O worktree abre como workspace abaixo do repositório e mostra o branch e as alterações não commitadas.
- **Mesclar e fechar worktree** traz o branch de volta para o repositório e limpa tudo; **Fechar worktree** mantém o branch.
- **Testar com vários agentes…** dá a mesma tarefa para até quatro agentes, cada um no próprio worktree.
- **Comparar lado a lado** mostra uma coluna por tentativa, com as alterações e uma prévia da página.
- **Pegar este arquivo** copia um arquivo de outra tentativa.
- **Mesclar este e fechar os outros** fica com a tentativa que você escolher.
- Nada é forçado: um conflito interrompe a operação e abre o grafo do Git, e trabalho não commitado nunca é descartado sem perguntar.
- Os agentes podem criar e mesclar worktrees por conta própria com a CLI do cozzle.

**GitHub, GitLab, Gitea, Forgejo, Bitbucket** ([detalhes](docs/wiki/GitHub.md))
- O painel Git mostra o pull request do branch com os checks, a decisão de revisão e os comentários não resolvidos, usando o seu `gh` já autenticado. **Criar PR**, **Mesclar** (confirmado ali mesmo) e enviar ao agente, com um clique, os logs dos checks com falha ou os comentários de revisão.
- **Issues** lista as issues abertas do repositório; **Iniciar** cria um worktree, abre uma aba `#123` e coloca o seu agente na issue. As que passam do limite de agentes esperam numa fila.
- O mesmo funciona no GitLab (gitlab.com e auto-hospedado) com o seu `glab` autenticado, e no Gitea e Forgejo com `tea` (sem comentários de revisão e logs). O Bitbucket tem só links. Servidores auto-hospedados são reconhecidos pelo nome ou pela configuração `gitHosts`; qualquer outro servidor é git comum.

**Agentes e avisos** ([detalhes](docs/wiki/AI-Agents.md))
- Execute `claude` ou `codex` em um terminal do cozzle como sempre; o cozzle explica ao agente como usar o navegador, os terminais e o editor, sem nada para configurar.
- A linha da aba de cada agente mostra o branch e o estado: **Trabalhando** (pulsando), **Aguardando Resposta** ou **Concluído**.
- Notificações de turnos concluídos, pedidos de permissão e mensagens dos agentes, no app e como notificações do sistema; clique em uma para ir até a aba.
- As notificações do sistema podem ser desligadas por tipo (**Precisa de resposta**, **Vez concluída**, **Falhas**), e o **Som** também ([detalhes](docs/wiki/Settings.md#general)).
- Quando várias abas retomam a mesma sessão do Claude Code, só a mais recente recebe o estado e as notificações dela ([detalhes](docs/wiki/AI-Agents.md#subagents)).
- Cada aba mostra quantas você ainda não leu, e **Pendentes** reúne todos os pedidos em aberto no topo das Notificações.
- Cartão de permissão: responda a uma permissão, uma pergunta ou a aprovação de um plano com **Permitir**, **Permitir na sessão**, **Negar** ou uma linha de opção (em múltipla escolha, marque várias e clique em **Enviar**); **Ir para o terminal** abre a aba que perguntou, **×** fecha o cartão, e ele some assim que o pedido é respondido em qualquer lugar. No macOS e no Linux a notificação do sistema também tem os botões ([detalhes](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Os subagentes aparecem abaixo da aba que os iniciou, com o estado: **Em execução**, **Aguardando Resposta**, **Concluído**, **Falhou**, **Cancelado** ou **Desconhecido**; clique em um para acompanhar o registro ao vivo, somente leitura, ao lado do principal ([detalhes](docs/wiki/AI-Agents.md#subagents)).
- Os colegas de uma equipe de agentes abrem como abas de terminal ao lado do líder.
- Agentes controlam qualquer aba pelo ID: digitam em terminais, enviam teclas como Ctrl+C, esperam uma saída, leem o texto não salvo de um editor, salvam, recarregam e movem abas. Antes de digitar em uma aba de terminal que não criou, um cartão pergunta a você: **Permitir**, **Permitir nesta aba** ou **Negar** ([detalhes](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)).
- A barra de status mostra o modelo, o contexto restante e os limites do plano de cada agente em execução (5 horas, semanal, semanal por modelo e uso extra).
- O painel Agente mostra o que Claude Code e Codex carregam no workspace: regras, skills, subagentes, comandos, servidores MCP e hooks.
- A lista de sessões mostra as sessões recentes; **Retomar Esta Sessão** continua uma delas.
- Depois de reiniciar, os agentes que estavam rodando continuam a sessão na mesma aba.
- Manter acordado: o computador não entra em repouso enquanto um agente trabalha.
- Pular pedidos de permissão: uma chave opcional, desligada por padrão.
- Outros agentes de terminal: Gemini CLI, Qwen Code, GitHub Copilot CLI e OpenCode informam Trabalhando, Aguardando e Concluído por hooks que o cozzle passa a eles ao iniciar, e Gemini CLI, Qwen Code e OpenCode também mostram modelo e contexto na barra de status. Goose, Amp, Aider, Cursor CLI, Kiro CLI e Crush ganham nome na aba, Trabalhando pela saída e Aguardando a partir das próprias notificações ou do sino. Todos ganham restauração de sessão quando a documentam; os pedidos de permissão do Qwen Code, GitHub Copilot CLI (no modo padrão) e OpenCode aparecem no cartão com **Permitir** e **Negar** e são respondidos pelos próprios hooks, enquanto Gemini CLI, Codex e os demais são respondidos no terminal (**Ir para o terminal**) ([detalhes](docs/wiki/AI-Agents.md#agent-support-levels)).

**Terminal** ([detalhes](docs/wiki/Terminal.md))
- As abas de terminal rodam no motor de terminal Ghostty e podem usar a fonte e as cores do seu Ghostty.
- Os terminais continuam rodando quando o cozzle reinicia ou se atualiza.
- Ao sair com algo em execução, escolha **Encerrar tudo e sair** ou **Continuar em segundo plano**.
- A aba recebe o nome do programa que roda nela, como Claude Code ou `npm run dev`.
- Busque texto no terminal, incluindo o histórico de rolagem.
- Clique em um link para abrir no navegador do cozzle ou no navegador padrão, ou para copiar.
- Cole uma imagem para o Claude Code ou o Codex ler; arquivos são colados como caminhos, e uma colagem de várias linhas pergunta antes.
- Menu de contexto: copiar, colar, limpar, dividir e abrir um novo terminal na mesma pasta.
- Configurações de fonte, tamanho, tema de cores, cursor, campainha, velocidade de rolagem e histórico de rolagem ([detalhes](docs/wiki/Settings.md#terminal)).
- As teclas de edição de linha do macOS, como `⌘←` e `⌥⌫`, funcionam como em outros apps.
- Fechar uma aba com um programa em execução pergunta antes.

**Navegador** ([detalhes](docs/wiki/Browser.md))
- As abas do navegador usam a visualização web do sistema operacional; entre uma vez e todas as abas continuam conectadas, mesmo depois de reiniciar.
- A barra de endereço abre endereços da web e arquivos locais, e busca com o buscador que você escolher.
- Tamanhos de dispositivo predefinidos: ajustado, celular, tablet, PC e TV; em um painel estreito a linha rola para o lado.
- Os agentes clicam, digitam e leem a página, o console e a rede na aba que você vê.
- Os agentes desenham caixas, destaques, setas e rótulos na página para mostrar do que estão falando.
- Ferramentas de página (WebMCP): quando um site oferece ferramentas para agentes de IA, os agentes as usam em vez de sair clicando pela página.
- Modo Design (macOS): clique em um elemento da página e escreva o que deve mudar; seu agente recebe o seletor, os estilos e uma captura ([detalhes](docs/wiki/Browser.md#design-mode)).
- Os diálogos da página (alert, confirm, prompt) aparecem como um cartão na própria aba, e as outras abas continuam utilizáveis (macOS).
- Os downloads vão para a pasta Downloads.
- Logins salvos (macOS): as senhas ficam nas Chaves, e os agentes preenchem no site exato sem nunca vê-las; por padrão, o cozzle pergunta a você antes; ao entrar à mão, uma barra oferece salvar ou atualizar a senha ([detalhes](docs/wiki/Browser.md#saved-logins)).
- As chaves-senha ficam com você: só você pode iniciar um pedido de chave-senha, nunca um agente (no macOS, isso exige uma versão com a permissão de chaves-senha da Apple, que as versões atuais não têm).
- Extensões (macOS 15.4 ou posterior) e scripts de usuário, instalados só por você.
- Inspetor web, zoom, página inicial para novas abas e impressão no macOS.

**Git** ([detalhes](docs/wiki/Git-Graph.md))
- Aba de grafo do Git: trilhas de commits, rótulos de branches e tags, avatares dos autores, busca, detalhes do commit com os arquivos alterados e colunas que se redimensionam arrastando (numa aba estreita, a tabela e a barra de ferramentas rolam na horizontal).
- O grafo se mantém atualizado com fetch em segundo plano.
- Barra de ferramentas: fetch, pull, push, publicar um branch, criar um branch e stash.
- Ações do grafo pelo menu de contexto: checkout, criar branches e tags, cherry-pick, revert, merge, rebase, reset, squash, remover um commit, editar uma mensagem, comparar commits e abrir no host de código (GitHub, GitLab, Bitbucket, Gitea, Forgejo).
- Os stashes aparecem no grafo: aplique, retire, veja, crie um branch a partir deles ou descarte.
- Barra de conflitos: mostra a operação e os arquivos em conflito, com **Aceitar atual**, **Aceitar recebido** e **Aceitar ambos** por arquivo ou por conflito.
- Conflitos com resposta certa são resolvidos para você, e uma resolução feita uma vez é reaproveitada.
- Ações que perdem trabalho (hard reset, push forçado, apagar um branch ou uma tag) perguntam antes.
- Painel Controle de Código-Fonte: veja as alterações por repositório; stage, unstage, descartar, commit, **Commit e enviar**, **Commit e sincronizar**, amend, trocar de branch e stash.
- Comente linhas de uma alteração nesse painel e envie os comentários com **Enviar** ao agente que editou o arquivo por último ([detalhes](docs/wiki/Side-Panels.md#source-control)).

**Arquivos e editor** ([detalhes](docs/wiki/File-Editor.md))
- Árvore de arquivos com as cores de estado do Git e um menu de contexto para criar, renomear, mover, copiar e apagar (para o Lixo).
- **IA editando**, abaixo da árvore, lista os arquivos que um agente está editando ou acabou de editar, com o nome do agente.
- Abas de editor com realce de sintaxe para 35 linguagens, entre elas TypeScript, Python, Go, Rust, Java, Swift, C/C++, Dart, Vue e Dockerfile.
- Teclas do Vim opcionais: modos normal, inserção e visual, operadores com movimentos e objetos de texto, contagens, repetição com `.`, registradores e `:w`/`:q` ([detalhes](docs/wiki/File-Editor.md#vim-keys)).
- **Pontos de restauração** abaixo da árvore: os arquivos de cada vez do agente ficam salvos à parte do histórico do Git; veja o que mudou desde então ou restaure os arquivos até ali.
- Edição: vários cursores e seleção em coluna, expandir a seleção pela sintaxe, ir para arquivo, ir para símbolo, voltar e avançar, e barras de alteração em relação ao último commit com **Reverter alteração**.
- Servidores de linguagem: autocompletar, cartões de tipos e de assinatura, ir para a definição, encontrar referências e implementações, renomear em vários arquivos com prévia, formatar (também ao salvar) e símbolos do espaço de trabalho, tudo no menu de contexto e na paleta de comandos.
- O trabalho mais pesado vai para o agente ao lado do editor: **Perguntar ao agente**, **Corrigir com agente**, ou Claude Code e Codex em um terminal.
- Depurador para Python (debugpy) e C, C++, Rust e Swift (lldb-dap): pontos de interrupção com condições, execução passo a passo, pilha de chamadas, variáveis, expressões de inspeção e um console de depuração ([detalhes](docs/wiki/File-Editor.md#debugger)).
- Arquivos grandes: edição até 20 MB e abertura somente leitura até 50 MB; em arquivos grandes, a quebra de linha e os servidores de linguagem ficam desligados para não deixar a digitação lenta ([detalhes](docs/wiki/File-Editor.md)).
- Os problemas aparecem na própria linha, coloridos pela gravidade, com a mensagem no fim da linha.
- Um contador de problemas no canto; `F8` e `⇧F8` vão para o próximo problema e para o anterior.
- Correções rápidas para um problema, pelo cartão dele ou pelo teclado.
- **Corrigir com agente** envia um problema para o Claude Code ou o Codex.
- **Perguntar ao agente** pergunta sobre as linhas selecionadas; uma alteração proposta aparece como um diff para você **Aplicar** ou **Descartar**.
- Uma resposta avulsa para após 3 minutos por padrão; o limite é uma configuração ([detalhes](docs/wiki/File-Editor.md#fix-with-agent-and-ask-agent)).
- Informações do commit na linha do cursor: quem alterou, quando e em qual commit; passe o ponteiro para ver os detalhes.
- Erros de arquivo em linguagem simples e com ações: **Recarregar do disco** ou **Manter minhas alterações** quando um arquivo mudou no disco, e **Tentar de novo** quando um salvamento falha.
- Avisos do servidor de linguagem resolvidos com um clique: **Confiar** na pasta, **Instalar** um servidor que falta ou **Tentar de novo** um que parou.
- Uma aba com alterações não salvas fica marcada, e fechá-la pergunta antes.

**Busca** ([detalhes](docs/wiki/Side-Panels.md#search))
- Busque em todo o workspace enquanto digita, com diferenciação de maiúsculas, palavra inteira e expressão regular.
- Limite a busca aos arquivos que você incluir ou excluir.
- Substitua uma ocorrência, um arquivo ou tudo.

**Configurações e atualizações** ([detalhes](docs/wiki/Settings.md))
- Salve as configurações **para todos** os projetos ou **no projeto**, em um arquivo que sua equipe pode compartilhar; a escolha fica no topo das Configurações.
- Busque as configurações pelo nome.
- A interface está em 8 idiomas e segue o idioma do sistema por padrão.
- **Permissões** mostra o que o cozzle pode usar no macOS; **Câmera** e **Microfone** pedem acesso ao macOS primeiro, para os sites que precisam deles ([detalhes](docs/wiki/Settings.md)).
- **Atualizar Agora** baixa a nova versão, verifica a assinatura e a soma de verificação e reinicia de onde você estava, com os terminais ainda rodando ([detalhes](docs/wiki/Security-and-Privacy.md#update-signatures)).
- Uma lista com todos os atalhos e, no macOS, uma barra de menus completa.
- Se o cozzle travar ou a janela parar de responder, ele salva um relatório no seu computador (nada é enviado) e avisa na próxima abertura; clique para mostrar o arquivo e anexe-o a uma issue ([detalhes](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

**Privacidade**: tudo roda na sua máquina, sem telemetria. Cada requisição de rede que o cozzle faz está listada em [Por que empresas podem confiar no cozzle](#enterprise).

## CLI do cozzle para agentes

`cozzle` é um comando que controla o app de dentro de um terminal do cozzle: abas, navegador, arquivos, worktrees e notificações. Os agentes o recebem, junto com o guia, automaticamente quando você inicia `claude` ou `codex` em um terminal do cozzle, então não há nada para configurar. Por exemplo, `cozzle browser open http://localhost:3000` abre uma página na aba do navegador que você vê.

Todos os comandos estão na página [cozzle CLI](docs/wiki/Cozzle-CLI.md) da wiki.

## Atalhos de teclado

| Ação | macOS |
|---|---|
| Paleta de comandos | `⇧⌘P` |
| Nova aba de terminal / navegador / grafo do Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Dividir à direita / abaixo com um novo terminal | `⌘D` / `⇧⌘D` |
| Próxima aba / aba anterior | `⇧⌘]` / `⇧⌘[` |
| Ir para a aba 1–10 / o workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Arquivos / Controle de Código-Fonte / Buscar / Agente | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Perguntar ao agente (no editor) | `⇧⌘I` |
| Configurações | `⌘,` |

Todos os atalhos, e as teclas para Linux e Windows, estão em [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md) na wiki.

<a id="enterprise"></a>
## Por que empresas podem confiar no cozzle

**Local em primeiro lugar.** O cozzle roda inteiramente na sua máquina. Não há conta nem servidor do cozzle, e ele não envia seu código, arquivos, saída de terminal ou prompts para lugar nenhum. O que seus agentes enviam aos próprios provedores fica entre você e essas ferramentas; o cozzle não intermedeia nem registra nada disso.

**Sem telemetria.** O código do cozzle não tem analytics, rastreamento de uso nem relatório de falhas. Você mesmo pode conferir: todas as requisições de saída estão listadas abaixo.

<a id="network-access"></a>
**Acesso à rede, na íntegra.** Fora as páginas que você (ou um agente) abre em uma aba de navegador, o cozzle faz apenas estas requisições:

| Quando | Requisição | O que é enviado |
|---|---|---|
| Uma aba de grafo do Git mostra os autores dos commits | Imagem de avatar do Gravatar (`gravatar.com/avatar/<md5>`). Para endereços `users.noreply.github.com`, do GitHub (`avatars.githubusercontent.com`, `github.com`). Quando o `origin` do repositório está no github.com, primeiro `GET https://api.github.com/repos/<owner>/<repo>/commits` para achar o avatar do autor no GitHub | Gravatar: apenas o hash MD5 do e-mail do autor. Noreply do GitHub: o id de usuário ou login que já é público no endereço. API do GitHub: o nome do repositório e os hashes de commit, nunca o e-mail nem token de login. As imagens ficam em cache em `~/.cache/cozzle/avatars-v2`. Um "sem imagem" é lembrado por um dia; erros de rede não são lembrados. |
| Você digita na barra de endereço algo que não é um endereço | Busca no buscador escolhido em Ajustes → Navegador → Buscador: Google (padrão), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE ou UOL | Só o texto digitado |
| O cozzle procura uma versão nova: 10 segundos depois de abrir, depois a cada 6 horas, e quando você escolhe "업데이트 확인…" (Procurar atualizações) no menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Atualizar agora** baixa então o zip da versão e o `SHA256SUMS.txt` de `github.com`, `release-assets.githubusercontent.com` e `objects.githubusercontent.com`. Em uma compilação a partir do código-fonte, **Instalar** executa `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` em uma aba de terminal visível, que baixa o script de `raw.githubusercontent.com` e depois os arquivos da versão acima. | Nada. Sem credenciais, só o cabeçalho `User-Agent: cozzle/<versão>`. Para parar a verificação automática, desligue Configurações → Geral → "업데이트 자동 확인" (Procurar atualizações automaticamente), ou coloque `"updateCheck": false` em `~/.config/cozzle/settings.json`. Um arquivo de configurações do workspace não consegue ligá-la nem desligá-la. |

**O uso do Claude não precisa de rede.** O cozzle não lê seu token de login do Claude Code nem as Chaves, e não chama nenhuma API de uso. O modelo, o contexto e os limites do plano vêm da própria linha de status do Claude Code na sua máquina, e o uso do Codex, do registro de sessão dele. ([como funciona](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**A CLI é local e restrita.** O comando `cozzle` alcança o app apenas neste computador, com um token aleatório que só os terminais abertos pelo cozzle recebem. Outros computadores não conseguem alcançá-lo, e requisições sem o token são rejeitadas. ([detalhes](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Sem controle remoto pelo celular, de propósito.** O cozzle não tem app móvel, servidor de retransmissão nem pareamento para comandar seus agentes de um telefone ou de outra rede. Isso exigiria um relé na nuvem ou uma porta aberta capaz de digitar em terminais com seu código e suas credenciais, então o cozzle deixa isso de fora pensando no uso empresarial. Tudo é comandado no computador onde ele roda.

**As atualizações são assinadas.** O arquivo de somas de cada versão é assinado com a chave própria da equipe, e o cozzle não instala uma atualização cuja assinatura ou soma não confira. ([detalhes](docs/wiki/Security-and-Privacy.md#update-signatures))

**O que o cozzle guarda no disco.** Configurações, o estado de restauração e os cookies e dados de sites do navegador, para você continuar conectado. O cozzle nunca guarda tokens ou chaves do Claude ou do Codex. Configurações → Navegador → Avançado → Dados de sites → **Limpar…** remove os dados do navegador. ([todos os arquivos](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**Os agentes nunca veem as senhas salvas, e os logins salvos existem só no macOS.** As senhas ficam nas Chaves do macOS, onde cada item pertence ao app que o salvou. No Linux e no Windows, qualquer app que rode como o mesmo usuário consegue ler os cofres de senhas, por isso o cozzle não salva logins neles. Os agentes podem preencher um login no site exato, mas não lê-lo, e só você pode iniciar um pedido de chave-senha. ([detalhes](docs/wiki/Browser.md#saved-logins))

**Você controla as permissões dos agentes.** Pular confirmações de permissão vem desligado por padrão, e só você pode ligar, nas Configurações. Um arquivo de configurações que vem com um projeto pode desligar, mas nunca ligar. ([detalhes](docs/wiki/AI-Agents.md#skip-permission-prompts))

**O conteúdo que os agentes leem é tratado como dado.** Páginas da web, arquivos, a saída do terminal e a saída de outros agentes podem conter texto escrito para conduzir um agente. O guia do cozzle orienta os agentes a aceitar instruções só de você e a perguntar antes de agir em um pedido que veio do conteúdo. ([detalhes](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Limites para agentes que iniciam agentes.** Um pedido inicia no máximo 4 agentes, um repositório comporta no máximo 8 worktrees desse tipo, e você recebe uma notificação toda vez que um agente inicia outros. A tarefa é passada como dado e nunca é executada como comando. ([detalhes](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Corrigir com agente e Perguntar ao agente enviam código só quando você clica.** Uma resposta avulsa pode ler arquivos, mas não executar comandos nem alterar arquivos, e uma alteração proposta só é aplicada quando você clica em **Aplicar**. ([detalhes](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Arquivos de projeto não podem executar código.** Um arquivo de configurações que vem com um repositório só pode mudar configurações de aparência e conveniência, e os servidores de linguagem só iniciam em pastas em que você confia. ([detalhes](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Ações de Git conservadoras.** O grafo do Git pede confirmação antes de um hard reset, de um push forçado e de cada exclusão de branch ou tag. O push forçado usa apenas a forma segura, que se recusa a sobrescrever commits remotos que você ainda não buscou. ([detalhes](docs/wiki/Security-and-Privacy.md#git-graph))

**Código aberto e auditável.** O cozzle usa a licença MIT. O app inteiro é uma única base de código Rust que você pode ler, compilar e auditar por conta própria.

**Licença permissiva, sem amarras para uso empresarial.** O cozzle é distribuído sob a [Licença MIT](LICENSE). Empresas podem usá-lo internamente ou comercialmente, modificá-lo e redistribuí-lo sem taxas, cadastros ou contagem de licenças, e nunca precisam publicar o próprio código. A única condição é manter o aviso de copyright e de licença nas cópias do cozzle; ele é fornecido como está, sem garantia. Nenhuma dependência é exclusivamente GPL. ([detalhes](docs/wiki/Security-and-Privacy.md#license))

## Como o cozzle é verificado

- **Cada push e pull request** compila e testa o cozzle no macOS, Linux e Windows, e roda o Clippy tratando avisos como erros.
- **As dependências** são verificadas com cargo-deny contra o banco de alertas do RustSec e uma lista de licenças compatíveis com MIT, e vêm apenas do crates.io. O Dependabot propõe atualizações toda semana.
- **Análise estática** com CodeQL, e toda semana o OpenSSF Scorecard pontua as práticas de segurança do repositório (selo acima).
- **Testes de propriedades e fuzzing** enviam entradas aleatórias aos analisadores que leem dados externos (saída do Git, respostas de servidores, URLs remotas, snippets), para que uma entrada malformada não derrube o app. O fuzzing roda em cada pull request e toda semana.
- **As versões** são compiladas pelo workflow de release, com checksums assinados, uma assinatura Sigstore, proveniência SLSA Build Level 3 e um SBOM CycloneDX.

Detalhes: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Para organizações

- **Configurações que a TI define.** Um perfil de configuração do macOS distribuído pelo seu MDM, uma chave do registro do Windows ou um arquivo no Linux podem desativar a execução sem pedir permissão, extensões, scripts de usuário, logins salvos, a verificação de atualizações, Corrigir com agente / Perguntar ao agente, pastas remotas e o Modo Design, manter **Perguntar antes de agentes usarem logins salvos** ligado, e limitar com quais agentes o cozzle trabalha e quantos iniciam de uma vez. Essas linhas mostram **Gerenciado pela sua organização** e não podem ser alteradas.
- **Downloads verificáveis.** Cada arquivo da versão traz uma prova de build do GitHub (`gh attestation verify <arquivo> -R teamBuzzle/cozzle`) e uma soma de verificação assinada, para que a equipe de segurança possa aprovar o cozzle mesmo antes da assinatura de código da plataforma ([detalhes](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Um registro de auditoria local.** Uma linha por ação de agente (comandos, páginas abertas, respostas a permissões, logins preenchidos, merges de worktree) em um arquivo só neste computador. Senhas e texto digitado nunca são gravados.
- **Funciona atrás de um proxy corporativo.** Os terminais mantêm suas configurações de proxy e certificados, e a verificação de atualizações do cozzle segue o proxy do sistema.

Como configurar, com arquivos de exemplo: [For organizations](docs/wiki/For-Organizations.md).

Questionário de segurança: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Compilar a partir do código-fonte

É preciso uma toolchain estável e recente do Rust (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # gera target/release/cozzle e target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # abre pastas como workspaces; sem argumentos, restaura a última sessão
```

No macOS, `scripts/bundle-dev.sh release` compila e abre um `cozzle.app` de desenvolvimento. Os requisitos e os detalhes estão em [Getting started](docs/wiki/Getting-Started.md#build-from-source) na wiki.

## Plataformas suportadas

- **macOS**: a plataforma principal. O cozzle é desenvolvido e usado diariamente no macOS.
- **Linux** (x86_64, aarch64) **e Windows** (x86_64) têm suporte completo: compilados e testados no CI a cada push para `main`, em pull requests e toda semana. Funcionam os terminais, os agentes, o Git, os arquivos, o navegador, **Atualizar Agora** (no lugar, com assinatura verificada), manter acordado, as notificações e os logins salvos, como no macOS. Os logins ficam em um cofre criptografado que você abre com uma senha mestra, porque nesses sistemas qualquer programa que você executar pode ler o armazenamento de senhas do sistema. Só no macOS: modo de design, extensões do navegador, cartões de diálogo da página, `browser screenshot`, a barra para salvar senhas, o cartão de confirmação antes de agentes usarem logins salvos e a barra de menus. No Windows, os terminais terminam quando o app fecha (sem host de terminais). Tabela completa: [Suporte a plataformas](docs/wiki/Platform-Support.md). A integração com agentes exige zsh, bash ou sh.
- A interface está disponível em português do Brasil, inglês, coreano, japonês, chinês simplificado, espanhol, alemão e francês. Escolha em Ajustes → Geral → Idioma; por padrão, segue o idioma do sistema.

## Contribuições / Feedback

O cozzle é desenvolvido pelo time Buzzle, e pull requests de qualquer pessoa são bem-vindos. Para uma mudança maior, abra antes uma issue para combinar a abordagem e siga os [passos para pull requests](CONTRIBUTING.md#pull-requests). Você também pode [abrir uma issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) como relato de bug, pedido de recurso ou dúvida. As dúvidas podem ser escritas em qualquer idioma. Os guias de uso ficam na [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Por quê: o cozzle roda ao lado dos seus terminais, das sessões do navegador e das suas credenciais, então um membro do time revisa cada linha de um pull request externo, e só o time pode fazer o merge. Isso mantém fechado um caminho de ataque à cadeia de suprimentos e as promessas de privacidade verificáveis. A licença MIT continua permitindo auditar, fazer fork e mudar tudo. [Saiba mais](CONTRIBUTING.md#why-cozzle-works-this-way).

Quem mantém: a equipe Buzzle, que desenvolve e opera o Buzzle sem interrupção desde fevereiro de 2022. O cozzle é a ferramenta que a equipe usa todos os dias para construir o Buzzle, então é mantido porque a equipe depende dele: versões assinadas frequentes, verificação semanal de dependências e mudanças upstream, e uma licença MIT que permite à sua organização compilar e assinar a própria cópia a qualquer momento. [Detalhes](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Relate vulnerabilidades de segurança de forma privada por um [aviso de segurança](https://github.com/teamBuzzle/cozzle/security/advisories/new), e não em uma issue pública. Veja [SECURITY.md](SECURITY.md) e [CONTRIBUTING.md](CONTRIBUTING.md).

Documentos do projeto: [Governança](GOVERNANCE.md), [Código de conduta](CODE_OF_CONDUCT.md), [Roteiro](ROADMAP.md), [Arquitetura](docs/ARCHITECTURE.md), [Caso de garantia](docs/ASSURANCE_CASE.md) (em inglês).

## Licença

MIT. Veja [LICENSE](LICENSE).
