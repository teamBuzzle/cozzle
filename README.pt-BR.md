[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | **Português (Brasil)**

<h1 align="center"><img src="assets/icon/cozzle-512.png" width="56" height="56" alt="" align="absmiddle"> cozzle</h1>

<h3 align="center">O ADE para desenvolvedores web</h3>

<p align="center">
  <a href="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml"><img src="https://github.com/teamBuzzle/cozzle/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://scorecard.dev/viewer/?uri=github.com/teamBuzzle/cozzle"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/scorecard.svg" alt="OpenSSF Scorecard"></a>
  <a href="https://www.bestpractices.dev/projects/17648"><img src="https://www.bestpractices.dev/projects/17648/badge" alt="OpenSSF Best Practices"></a>
  <a href="https://codecov.io/gh/teamBuzzle/cozzle"><img src="https://codecov.io/gh/teamBuzzle/cozzle/graph/badge.svg" alt="Test coverage"></a>
  <a href="https://api.reuse.software/info/github.com/teamBuzzle/cozzle"><img src="https://api.reuse.software/badge/github.com/teamBuzzle/cozzle" alt="REUSE compliant"></a>
  <a href="https://slsa.dev"><img src="https://slsa.dev/images/gh-badge-level3.svg" alt="SLSA Build Level 3"></a>
  <a href="https://github.com/teamBuzzle/cozzle/releases"><img src="https://raw.githubusercontent.com/teamBuzzle/cozzle/badges/downloads.svg" alt="Downloads"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Windows%20%7C%20Linux-blue" alt="Platforms: macOS, Windows and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

<p align="center">Quando seu agente corrige uma interface web, ele mesmo confere o resultado na aba do navegador que você está vendo. Terminal, navegador e Git ficam numa janela só. O agente trabalha também nos sites em que você já entrou e nunca vê suas senhas.</p>

<p align="center"><img src="assets/screenshots/agent-demo-v2.gif" alt="Um agente marca um botão que transborda na página, corrige e confere; vários agentes mostram seu estado lado a lado; um pedido de permissão é respondido em um cartão"></p>

<a id="install"></a>
## Instalação

**macOS** (Apple silicon e Intel). Rode no terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh | sh
```

O script baixa a versão mais recente, confere com `SHA256SUMS.txt` e coloca o `cozzle.app` em `/Applications` (ou `~/Applications`). Quando sai uma versão nova, o cozzle mostra **Atualizar Agora** e se atualiza do mesmo jeito.

Ou com Homebrew:

```sh
brew install --cask teambuzzle/cozzle/cozzle
```

Você também pode baixar o `.dmg` em [Releases](https://github.com/teamBuzzle/cozzle/releases). O app não é assinado com um Apple Developer ID, então o macOS bloqueia a primeira abertura, e a partir do macOS 15 clicar com o botão direito → Abrir não resolve mais. O comando de instalação e o Homebrew evitam isso porque removem o atributo de quarentena do download. Com o `.dmg`, tente abrir o cozzle uma vez, depois vá em Ajustes do Sistema → Privacidade e Segurança e clique em **Abrir Mesmo Assim**, ou rode `xattr -dr com.apple.quarantine /Applications/cozzle.app`.

**Linux** (x86_64 e aarch64; glibc 2.39 ou mais recente, como Ubuntu 24.04, com WebKitGTK 4.1). O mesmo comando coloca `cozzle` e `cozzle-cli` em `~/.local/bin` e uma entrada de menu em `~/.local/share/applications`. Para atualizar, rode de novo ou clique em **Atualizar Agora** no cartão de atualização, que substitui os dois arquivos no lugar. Para instalar para todos os usuários e atualizar com o gerenciador de pacotes, adicione uma vez o repositório assinado do cozzle ([passos](docs/wiki/Getting-Started.md#install-with-apt-or-dnf-linux)) e rode `sudo apt install cozzle` (Ubuntu 24.04 ou mais recente, Debian 13) ou `sudo dnf install cozzle` (Fedora 44 ou mais recente). A chave de assinatura é `8860E4F23953A5690FEEE3F724467D7DF2CC1F4B`, válida até 2031-12-26.

**Windows** (x86_64). Baixe `cozzle-v<versão>-windows-x86_64.zip` em [Releases](https://github.com/teamBuzzle/cozzle/releases), descompacte e rode `cozzle.exe`. Os binários não têm assinatura de código, então o SmartScreen pode avisar na primeira execução (Mais informações → Executar assim mesmo).

**Com um prompt** (macOS, Linux e Windows). Se você já usa um agente de programação como Claude Code, Codex ou Gemini CLI, cole este texto nele. Ele pede que o agente instale o cozzle e responda no seu idioma:

```text
Install cozzle (https://github.com/teamBuzzle/cozzle) on this computer.
Download https://raw.githubusercontent.com/teamBuzzle/cozzle/main/docs/AGENT_INSTALL.md with curl, read all of it, then follow it.
Ask me before anything that needs my password or replaces an installed cozzle.
Answer in my language.
```

O agente segue os [passos de instalação para agentes](docs/AGENT_INSTALL.md). Ele confere o download com `SHA256SUMS.txt` e pergunta antes de substituir um cozzle já instalado. No fim, informa a versão, onde o cozzle está e como removê-lo. Os arquivos são os mesmos de cima, então o que foi dito sobre a falta de assinatura também vale aqui.

Detalhes e solução de problemas: [Getting started](docs/wiki/Getting-Started.md#1-install).

Funciona com o Claude Code, o Codex e outros agentes de terminal. ADE quer dizer ambiente de desenvolvimento agêntico (Agentic Development Environment). A equipe Buzzle faz o cozzle em Rust com [gpui](https://www.gpui.rs/) e o usa todo dia para desenvolver o Buzzle.

Tudo roda no seu computador. O app cozzle roda localmente, e os agentes que você conecta falam com as APIs dos próprios provedores.

## Destaques

- **Agent Browser Point: Seu agente aponta na página.** Em vez de descrever um problema com palavras, ele desenha uma caixa, uma seta e um rótulo no ponto exato da aba do navegador que você está vendo. Você não precisa pedir.
- **Veja a página enquanto o agente a constrói.** O agente escreve o código e testa a página na aba do navegador que está na sua frente. Você vê cada clique, e o agente pode desenhar uma caixa em volta do que quer mostrar. Se algo estiver errado, ele corrige e confere de novo.
- **Confira o que mudou antes de aceitar.** O cozzle salva os arquivos antes de cada turno do Claude Code, lista os arquivos que um agente está editando agora e deixa você comentar linhas do diff para o agente.
- **Saiba qual agente precisa de você.** A aba que espera por você fica amarela na barra lateral, e os pedidos de permissão chegam num cartão que você responde sem caçar o terminal.
- **Dê uma tarefa para vários agentes e fique com o melhor resultado.** Cada agente ganha o próprio git worktree, então as tentativas nunca se atropelam. Compare lado a lado, faça o merge da que você gostou e feche o resto.
- **Continue de onde parou.** Os terminais continuam rodando quando o cozzle reinicia ou se atualiza. Workspaces, abas e páginas do navegador voltam, e os agentes retomam a sessão.
- **Seu código fica com você.** Sem conta, sem servidor do cozzle e sem telemetria. A licença é MIT.

## Recursos

<table>
  <tr>
    <td width="50%" valign="top">
      <h3>Agent Browser Point</h3>
      <p>Seu agente mostra do que está falando, direto na página. Ele desenha caixas, setas e rótulos na aba do navegador que você está vendo, e você não precisa adivinhar de qual botão se trata.</p>
      <ul>
        <li>Serve para explicar bugs, comentar o design e fazer revisões: a marca fica no próprio elemento, com uma explicação de uma linha.</li>
        <li>Responda na própria marca. Seu agente pode perguntar ali “este botão ou o outro?”, e você pode remover as marcas de que não precisa.</li>
        <li>As marcas acompanham a rolagem da página e nunca bloqueiam seus cliques.</li>
        <li>Elas continuam depois de recarregar ou reiniciar, até a aba ir para outro endereço ou o agente apagá-las.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md#agent-browser-point">Mais →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/browser.gif" width="480" alt="Um agente marca com uma caixa vermelha e um rótulo um botão que ultrapassa o cartão, corrige e marca em verde"></td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <h3>Agentes lado a lado</h3>
      <p>Inicie qualquer agente de código compatível instalado, ou um terminal comum, no próprio git worktree e branch, direto do menu de contexto de um repositório. <b>Testar com vários agentes…</b> dá a mesma tarefa para até quatro agentes de uma vez. Quando terminam, <b>Comparar lado a lado</b> mostra uma coluna por tentativa, com as alterações e uma prévia da página, e <b>Mesclar este e fechar os outros</b> fica com a vencedora.</p>
      <ul>
        <li><b>Pegar este arquivo</b> copia um único arquivo de outra tentativa.</li>
        <li><b>Mesclar e fechar worktree</b> traz o branch de volta e limpa tudo; <b>Fechar worktree</b> mantém o branch. Uma pasta com arquivos que o Git ignora, como <code>.env</code>, vai para a lixeira.</li>
        <li>Um conflito interrompe a operação e abre o grafo do Git. Trabalho não commitado nunca é descartado sem perguntar.</li>
        <li>Os agentes podem criar worktrees e fazer o merge deles por conta própria com a CLI do cozzle.</li>
      </ul>
      <p><a href="docs/wiki/Workspaces-and-Tabs.md#worktree-per-agent">Mais →</a></p>
    </td>
    <td width="50%" valign="top"><img src="assets/screenshots/features/agents.gif" width="480" alt="Três agentes trabalham na mesma tarefa em worktrees separados, e os resultados são comparados em colunas"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Navegador integrado</h3>
      <p>As abas do navegador usam a visualização web do sistema, e os agentes controlam a mesma aba que você está olhando. Eles abrem páginas, clicam, digitam, leem o console e a rede, e desenham caixas, setas e rótulos para mostrar do que estão falando. Entre uma vez e todas as abas continuam conectadas, mesmo depois de reiniciar. Em um Mac com chip da Apple, as abas também podem usar o Chromium, um download opcional com logins próprios.</p>
      <ul>
        <li><b>Modo Design</b>: clique em um elemento e descreva a mudança; seu agente recebe o seletor, os estilos e uma captura.</li>
        <li>Tamanhos de dispositivo para celular, tablet, PC e TV, e ferramentas de página (WebMCP) quando um site as oferece para agentes, com um selo WebMCP na barra de endereço que mostra a lista.</li>
        <li>Formulários que um site marca para agentes também viram ferramentas de página: o agente preenche o formulário, e você confere e envia, a menos que o site permita o envio. Se as ferramentas de página de um site estiverem mal configuradas, o cozzle mostra os problemas ao agente e no console da página.</li>
        <li>Os logins salvos ficam nas Chaves do macOS, ou em um cofre criptografado no Linux e no Windows. Os agentes podem preenchê-los no site exato, mas nunca os veem, e quando você entra ou se cadastra à mão uma barra oferece salvar a senha.</li>
        <li>Só você pode iniciar um pedido de chave-senha, nunca um agente. No macOS, isso exige uma versão com a permissão de chaves-senha da Apple, que as versões atuais não têm.</li>
        <li>Quando um agente precisa que você entre na conta, digite um código ou resolva um captcha, a aba do navegador avisa numa barra acima da página, com os botões Agora não e Já fiz, o ícone da aba virando uma mão e uma notificação com som.</li>
        <li>Um agente que testa com outra conta abre o site em uma sessão separada (<code>browser open --session qa</code>), com cookies e armazenamento próprios, então seus logins continuam como estão. A aba mostra um ícone de cookie, e a barra lateral acrescenta <b>Login separado</b> e o nome da sessão.</li>
        <li>Um pop-up de login abre sobre a página que o pediu e devolve o resultado a ela, como em um navegador comum. O endereço real sempre aparece no topo, e os agentes o controlam como qualquer outra aba.</li>
        <li>A barra de endereço abre endereços e arquivos locais e busca no buscador que você escolher. Os downloads vão para a pasta Downloads.</li>
        <li>Extensões (macOS 15.4 ou posterior, Windows) e scripts de usuário que só você instala, inspetor web, zoom, página inicial, impressão no macOS e diálogos da página como um cartão na própria aba, para que as outras abas continuem utilizáveis.</li>
      </ul>
      <p><a href="docs/wiki/Browser.md">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/browser.png" width="480" alt="Um agente trabalha no terminal e recarrega uma página local na aba do navegador ao lado"><br><br><img src="assets/screenshots/features/webmcp-badge.png" width="480" alt="O selo WebMCP na barra de endereço, aberto com a lista de duas ferramentas que a página oferece: search_flights e book_flight"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Grafo do Git</h3>
      <p>A aba do grafo do Git mostra as trilhas de commits, os rótulos de branches e tags, os avatares dos autores e os arquivos que cada commit alterou. Ela faz fetch em segundo plano, então continua atualizada enquanto os agentes fazem push. O trabalho do dia a dia está a um clique com o botão direito, e tudo o que pode perder trabalho pergunta antes.</p>
      <ul>
        <li>Checkout, branch, tag, cherry-pick, revert, merge, rebase, reset, squash, remover um commit, editar uma mensagem, comparar commits e abrir no host de código.</li>
        <li>Barra de ferramentas para fetch, pull, push, publicar, novo branch e stash; os stashes aparecem no grafo.</li>
        <li>Uma barra de conflitos com <b>Aceitar atual</b>, <b>Aceitar recebido</b> e <b>Aceitar ambos</b>. Conflitos com resposta certa se resolvem sozinhos, e uma resolução que você já fez uma vez é reaproveitada.</li>
        <li>Antes que o Git substitua um arquivo que ele ignora, como um <code>.env</code> local, o cozzle para e diz qual é.</li>
        <li>Busca e colunas que você redimensiona arrastando; numa aba estreita, tudo rola para o lado.</li>
      </ul>
      <p><a href="docs/wiki/Git-Graph.md">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/git-graph.gif" width="480" alt="A aba do grafo do Git com trilhas de branches, os detalhes de um commit e o menu de contexto"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Editor de arquivos</h3>
      <p>Abra um arquivo pela árvore e edite ao lado dos seus agentes, com realce de sintaxe para 35 linguagens e servidores de linguagem para autocompletar, ir para a definição, referências, renomear e formatar. Os problemas aparecem na própria linha, e <b>Corrigir com agente</b> passa um deles para o seu agente. Selecione algumas linhas e use <b>Perguntar ao agente</b>; uma alteração proposta aparece como um diff para você <b>Aplicar</b> ou <b>Descartar</b>.</p>
      <ul>
        <li>Uma árvore de arquivos com as cores de estado do Git, que cria, renomeia, move, copia e apaga (para o Lixo).</li>
        <li>Vários cursores, seleção em coluna, expandir a seleção pela sintaxe, ir para arquivo ou símbolo, voltar e avançar, e barras de alteração em relação ao último commit com <b>Reverter alteração</b>.</li>
        <li>Os servidores de linguagem também trazem cartões de tipo e de assinatura, implementações, renomear com prévia, formatar ao salvar e símbolos do workspace. Os avisos oferecem <b>Confiar</b>, <b>Instalar</b> ou <b>Tentar novamente</b> com um clique.</li>
        <li>Um contador de problemas no canto, <code>F8</code> e <code>⇧F8</code> para percorrer os problemas, e correções rápidas pelo cartão ou pelo teclado.</li>
        <li>ESLint, Biome e Ruff rodam ao lado do servidor de linguagem quando o projeto tem a configuração deles; seus problemas e correções rápidas aparecem no mesmo lugar.</li>
        <li>Quando o projeto tem configuração de formatador, salvar formata o arquivo com ele (Prettier, Biome, Ruff, rustfmt; gofmt para Go), em pastas confiáveis.</li>
        <li>Um painel <b>Problemas</b> lista os problemas dos arquivos abertos por arquivo; um clique leva até lá e <b>Corrigir com agente</b> entrega ao seu agente.</li>
        <li>Teclas do Vim opcionais e um depurador para Python e para C, C++, Rust e Swift.</li>
        <li>Quem alterou a linha do cursor, quando e em qual commit.</li>
        <li>Arquivos de até 20 MB abrem para edição e até 50 MB em somente leitura; a quebra de linhas longas e os servidores de linguagem desligam onde deixariam a digitação lenta.</li>
        <li>Os erros vêm em linguagem simples e com uma saída: <b>Recarregar do disco</b> ou <b>Manter minhas alterações</b> quando um arquivo mudou no disco, <b>Tentar novamente</b> quando um salvamento falha. Abas não salvas ficam marcadas e perguntam antes de fechar.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/editor.gif" width="480" alt="O editor de arquivos mostra um problema na linha, e Corrigir com agente o envia para o agente"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Imagens e vídeos</h3>
      <p>Veja uma imagem ou um vídeo sem sair do cozzle. As imagens abrem em um visualizador com zoom, animação e detalhes: dimensões, cor, câmera, data e local.</p>
      <ul>
        <li>Deixe o ponteiro sobre o caminho de uma imagem no terminal para vê-la ao lado e use ⌘-clique para abri-la no visualizador.</li>
        <li>Um SVG alterna entre imagem e texto.</li>
        <li>As imagens que você anexa ao Claude Code, as que ele lê e as que os mods dele desenham também aparecem no terminal.</li>
        <li>Vídeos (MP4, MOV, WebM) tocam no mesmo visualizador, com duração, codec, taxa de quadros e taxa de bits. <code>cozzle media</code> altera título, autor, palavras-chave e data, ou remove o local.</li>
      </ul>
      <p><a href="docs/wiki/File-Editor.md#view-an-image">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/images.png" width="480" alt="No terminal, um script lista as capturas de tela que salvou e a prévia de uma página de loja aparece abaixo do último caminho; ao lado, o visualizador mostra uma imagem de montanhas ao pôr do sol com seu tamanho, data da foto e câmera"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Terminais, abas e painéis</h3>
      <p>As abas de terminal rodam no motor Ghostty e podem usar a fonte e as cores do seu Ghostty. Elas continuam rodando quando o cozzle reinicia ou se atualiza, e cada aba recebe o nome do que roda nela, como Claude Code ou <code>npm run dev</code>. Divida a visualização em painéis, arraste abas entre eles e mantenha vários projetos abertos como workspaces.</p>
      <ul>
        <li>Busque no histórico de rolagem, abra um link no navegador do cozzle ou no navegador padrão, e cole uma imagem para o agente ler. Arquivos colados ou soltos em um terminal entram como caminhos, e uma colagem de várias linhas pergunta antes.</li>
        <li>Um menu de contexto para copiar, colar, limpar, dividir ou abrir um terminal na mesma pasta; teclas de edição de linha do macOS como <code>⌘←</code> e <code>⌥⌫</code>; configurações de fonte, tema, cursor, campainha, rolagem e histórico.</li>
        <li>Fechar uma aba com um programa rodando pergunta antes. Ao sair com algo em execução, escolha <b>Encerrar tudo e sair</b> ou <b>Continuar em segundo plano</b>.</li>
        <li>Quatro tipos de aba: terminal, navegador, grafo do Git e editor de arquivos. Renomeie, reordene, duplique e feche; o ícone da aba mostra o que roda nela. Redimensione ou oculte as duas barras laterais.</li>
        <li>Os <b>subespaços de trabalho</b> reúnem as abas de uma tarefa sob um nome na barra lateral. Clique no nome para ver só as abas dele, recolha-o ou filtre as notificações. A aba que um agente abre entra no grupo do terminal dele.</li>
        <li><b>Copiar ID da aba</b> copia uma linha para colar para um agente, com a aba e o comando que a controla.</li>
        <li>Clique com o botão direito numa aba para ver qual agente trabalha nela e ir até esse agente.</li>
        <li>Uma paleta de comandos com todas as ações, e as dicas de atalho aparecem enquanto você segura <code>⌘</code>.</li>
      </ul>
      <p><a href="docs/wiki/Terminal.md">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/terminal.gif" width="480" alt="Abas de terminal divididas em painéis, com uma aba arrastada para um painel novo"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>Revise o que os agentes mudaram</h3>
      <p><b>IA editando</b>, abaixo da árvore de arquivos, lista os arquivos que um agente está editando agora, com o nome do agente. Antes de cada turno do Claude Code, Gemini CLI, Qwen Code e GitHub Copilot CLI, o cozzle salva um ponto de restauração dos arquivos do workspace, separado do seu histórico do Git, para você ver o que um turno mudou e voltar os arquivos para qualquer turno anterior. No painel Alterações, você pode comentar linhas de uma alteração e enviar os comentários ao agente que editou o arquivo por último.</p>
      <ul>
        <li>Stage, unstage, descartar, commit, amend, <b>Commit e enviar</b> e <b>Commit e sincronizar</b> por repositório.</li>
        <li>O cartão do pull request mostra os checks, a decisão de revisão e os comentários em aberto, e envia ao agente, com um clique, o log de um check com falha ou os comentários.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#checkpoints">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/review.gif" width="480" alt="Os pontos de restauração listam os arquivos que um turno do agente alterou e os restauram até ali"></td>
  </tr>
  <tr>
    <td valign="top">
      <h3>O que cada agente carrega</h3>
      <p>O painel Agente tem uma aba para cada agente encontrado no computador ou no projeto, para você ver com o que ele trabalha antes de pedir algo.</p>
      <ul>
        <li>Suas instruções, regras, skills, subagentes, comandos, servidores MCP e hooks, com o arquivo de onde cada um vem.</li>
        <li><b>Sessões</b> lista as sessões anteriores, e um clique retoma uma.</li>
      </ul>
      <p><a href="docs/wiki/Side-Panels.md#agent">Mais →</a></p>
    </td>
    <td valign="top"><img src="assets/screenshots/features/agent-panel.png" width="480" alt="O painel Agente com uma aba para cada um de cinco agentes, mostrando as skills que o Claude Code carrega no projeto"></td>
  </tr>
</table>

### E tem mais

**Agentes e avisos** ([detalhes](docs/wiki/AI-Agents.md))
- Rode `claude` ou `codex` em um terminal do cozzle, como sempre. O cozzle explica ao agente como usar o navegador, os terminais e o editor; não há nada para configurar.
- A aba de cada agente mostra o branch e um selo **Trabalhando**, **Aguardando Resposta** ou **Concluído**. As abas contam as notificações não lidas, e **Pendentes** reúne todos os pedidos em aberto no topo das Notificações.
- Pedidos de permissão, perguntas e aprovações de plano aparecem num cartão com **Permitir**, **Permitir na sessão**, **Negar** ou as opções, e **Ir para o terminal** leva você até a aba que perguntou. Em um plano, você escolhe se o Claude Code segue sozinho ou pergunta a cada edição, e o botão diz em que modo ele segue. O cartão mostra o pedido inteiro, e no macOS, no Linux e no Windows a notificação do sistema tem **Negar** ([detalhes](docs/wiki/AI-Agents.md#answer-permissions-and-questions-from-cozzle)).
- Enquanto o pedido do agente não está visível no terminal dele, os botões do cartão ficam desligados e ele mostra **Responda no terminal**. Eles voltam quando o pedido aparece.
- Notificações do sistema para turnos concluídos, pedidos e falhas, com cada tipo e o som podendo ser desligados ([detalhes](docs/wiki/Settings.md#general)). Quando várias abas retomam a mesma sessão do Claude Code, só a mais recente avisa. No macOS, elas são agrupadas por espaço de trabalho, por aba ou todas juntas.
- Os subagentes aparecem abaixo da aba que os iniciou, com o estado, e um clique leva você a um subagente do Claude Code em execução no terminal do agente dele, onde você pode escrever para ele; os outros mostram o registro ao lado do principal ([detalhes](docs/wiki/AI-Agents.md#subagents)). Os comandos e monitores que o Claude Code deixa rodando após um turno também aparecem ali. Os colegas de uma equipe de agentes abrem como abas ao lado do líder e aparecem abaixo da aba dele, onde um clique fecha os que terminaram.
- As sessões do Claude Code que você envia para segundo plano aparecem na barra lateral com o estado. Clique para abrir em uma aba e receba uma notificação quando precisarem de você ([detalhes](docs/wiki/AI-Agents.md#see-background-sessions)). No macOS e no Linux.
- Os agentes controlam qualquer aba pelo ID: digitam, enviam teclas como Ctrl+C, esperam uma saída, leem o texto não salvo de um editor, e salvam, recarregam ou movem abas. Antes que um agente digite em um terminal que ele não abriu, você escolhe **Permitir**, **Permitir nesta aba** ou **Negar** ([detalhes](docs/wiki/Cozzle-CLI.md#typing-into-other-tabs)). **Permitir nesta aba** continua valendo depois que o cozzle reinicia.
- Os agentes fazem commit, push e abrem pull requests com `cozzle git` e `cozzle pr`; cada mudança espera antes a sua permissão ([detalhes](docs/wiki/Cozzle-CLI.md)).
- Os agentes reaproveitam uma aba que deixaram parada antes de abrir outra. As abas que você abriu, está vendo ou usou continuam suas ([detalhes](docs/wiki/Cozzle-CLI.md#reused-tabs)).
- Os agentes alteram ajustes com `cozzle settings set`. Uma alteração que enfraquece uma proteção, como o aviso ao colar, espera você escolher **Permitir** ([detalhes](docs/wiki/Cozzle-CLI.md#change-settings)).
- Os agentes podem usar o mesmo que você: ações do Git, arquivos, pull requests, pontos de interrupção, servidores de linguagem e logins salvos. O que apaga, publica ou instala algo espera a sua permissão ([detalhes](docs/wiki/Cozzle-CLI.md#other-commands)).
- A barra de status mostra o modelo, o contexto restante e os limites do plano de cada agente em execução: 5 horas, semanal, semanal por modelo e uso extra.
- O computador não entra em repouso enquanto um agente trabalha. Pular pedidos de permissão é uma chave opcional, desligada por padrão.
- Escreva regras uma vez nas Configurações, para todos os espaços de trabalho ou só um, e cada agente que você iniciar no cozzle as recebe.

**Pull requests e issues** ([detalhes](docs/wiki/GitHub.md))
- O painel Alterações mostra o pull request do branch pelo seu `gh` já autenticado, com **Criar PR** e **Mesclar** (confirmado ali mesmo).
- **Issues** lista as issues abertas; **Iniciar** cria um worktree, abre uma aba `#123` e coloca o seu agente na issue. As que passam do limite de agentes esperam numa fila.
- O GitLab (gitlab.com e auto-hospedado) funciona do mesmo jeito com `glab`, e o Gitea e o Forgejo com `tea`, sem comentários de revisão e logs. O Bitbucket tem só links. Um servidor auto-hospedado é definido na configuração `gitHosts`; qualquer outro remoto é git comum.

**Pastas remotas e contêineres**
- Arraste os workspaces na barra lateral para reordená-los; os worktrees acompanham o repositório.
- Fechar um worktree nunca descarta commits em silêncio: se eles não estiverem em nenhum branch, o cozzle pergunta e pode mantê-los em um novo.
- **Abrir Pasta Remota…** abre `usuario@host:/caminho` pelo `ssh` do sistema. Terminais e agentes rodam nesse host e se reconectam depois de reiniciar, e os painéis Arquivos, Busca e Alterações, o editor de arquivos e o grafo do Git trabalham no servidor pela mesma conexão ([detalhes](docs/wiki/Workspaces-and-Tabs.md#remote-folders-over-ssh)).
- **Logins SSH** (Ajustes → Terminal) entram nos seus servidores sem digitar, em terminais e para arquivos. **Testar** mostra se o servidor permite shell, SFTP ou os dois. A aba Arquivos envia e baixa por SFTP: solte arquivos, veja o progresso e escolha o que fazer quando o nome já existe. Senhas e frases secretas ficam nas Chaves do macOS ou no cofre criptografado, e os agentes precisam da sua aprovação ([detalhes](docs/wiki/Security-and-Privacy.md#saved-ssh-logins)).
- **Novo agente em contêiner** roda o Claude Code ou o Codex em `docker` ou `podman` com só a pasta do workspace montada: sem pasta pessoal, chaves SSH ou outros repositórios, com todas as capabilities removidas, e o login guardado em um volume ([detalhes](docs/wiki/Agent-Containers.md)).
- **Uso do computador** (macOS, experimental no Linux com X11 e no Windows, desativado por padrão) permite que um agente veja e use outro app, como notas ou e-mail. Você confirma cada app, uma barra mostra o que o agente faz e `⌃⌥Esc` o interrompe. No macOS, agentes também podem marcar itens no app e perguntar ali mesmo ([detalhes](docs/wiki/Computer-Use.md)).

**Busca** ([detalhes](docs/wiki/Side-Panels.md#search))
- Busque em todo o workspace enquanto digita, com diferenciação de maiúsculas, palavra inteira, expressões regulares e filtros para incluir ou excluir. Substitua uma ocorrência, um arquivo ou tudo.

**Configurações, atualizações e relatórios** ([detalhes](docs/wiki/Settings.md))
- Salve cada configuração para todos os projetos ou em um arquivo do projeto que a sua equipe pode compartilhar. Dá para buscar nas configurações, todos os atalhos estão listados e o macOS tem uma barra de menus completa.
- A interface vem em 8 idiomas e segue o idioma do sistema. As animações desligam quando a opção de reduzir movimento do sistema está ativada.
- **Permissões** mostra o que o cozzle pode usar no macOS; **Câmera** e **Microfone** pedem acesso ao macOS primeiro, para os sites que precisam deles.
- **Atualizar Agora** baixa a nova versão, confere a assinatura e a soma de verificação e reinicia de onde você estava, com os terminais ainda rodando ([detalhes](docs/wiki/Security-and-Privacy.md#update-signatures)).
- O cozzle procura uma versão nova depois de abrir e a cada 6 horas. Em Configurações → Geral, **Horário da verificação automática** passa a verificação para uma hora do dia, e **Verificar atualizações automaticamente** a desliga.
- Se o cozzle travar ou parar de responder, ele salva um relatório no seu computador, não envia nada e oferece o arquivo na próxima abertura para você anexar a uma issue ([detalhes](docs/wiki/Feedback-and-Issues.md#crash-and-hang-reports)).

Cada requisição de rede que o cozzle faz está listada em [Segurança e verificação de versões](#security).

## Agentes suportados

O cozzle reconhece estes agentes quando você os roda em um terminal do cozzle; instalar e entrar na conta de cada um fica por sua conta. Todos ganham o nome na aba, o selo **Trabalhando**, o computador acordado enquanto trabalham e **Aguardando Resposta** quando pedem algo a você pelos hooks, por uma notificação ou pela campainha do terminal. A tabela mostra o que mais o cozzle faz para cada um, com base no que o agente documenta.

| Agente | Comando | Trabalhando / Aguardando Resposta a partir de | Pedidos de permissão | Barra de status | Depois de reiniciar | Conhece os comandos do cozzle |
|---|---|---|---|---|---|---|
| **Claude Code** | `claude` | O próprio estado e os hooks | Cartão: permitir, negar ou escolher uma opção | Modelo, contexto, limites do plano | A mesma sessão | Sim |
| **Codex** | `codex` | O próprio estado e as notificações dele | No terminal | Modelo, contexto, limites | A mesma sessão | Sim |
| **Gemini CLI** | `gemini` | Hooks | No terminal | Modelo, contexto | A mesma sessão | Com a extensão nas Configurações |
| **Qwen Code** | `qwen` | O próprio estado e os hooks | Cartão: permitir ou negar | Contexto | A mesma sessão | Uma nota curta e o skill ao iniciar |
| **GitHub Copilot CLI** | `copilot` | Hooks | Cartão: permitir ou negar (modo padrão) | — | A mesma sessão | Skill do cozzle ao iniciar |
| **OpenCode** | `opencode` | Plugin (1.x) | Cartão: permitir ou negar | Modelo, contexto | A mesma sessão | — |
| **Goose** | `goose` | O próprio estado e a campainha | No terminal | — | A última sessão | Uma nota curta ao iniciar |
| **Amp** | `amp` | A saída e a campainha | No terminal | — | A última sessão | — |
| **Aider** | `aider` | A saída e a campainha | No terminal | — | A última sessão | — |
| **Cursor CLI** | `cursor-agent` | A saída, e as notificações depois que você as liga | No terminal | — | A última sessão | — |
| **Kiro CLI** | `kiro-cli` | A saída, e as notificações depois que você as liga | No terminal | — | A última sessão | — |
| **Crush** | `crush` | A saída, e as notificações depois que você as liga | No terminal | — | A última sessão | — |

Os subagentes na barra lateral aparecem para Claude Code, Codex, Gemini CLI, Qwen Code, GitHub Copilot CLI e OpenCode. O cozzle entrega os hooks só por arquivos próprios na hora de iniciar e nunca mexe na configuração do seu agente nem no repositório. Como cada um é conectado: [Agent support levels](docs/wiki/AI-Agents.md#agent-support-levels).

## CLI do cozzle para agentes

`cozzle` é um comando que controla o app de dentro de um terminal do cozzle: abas, navegador, arquivos, worktrees e notificações. Os agentes recebem o comando e o guia dele automaticamente quando você inicia `claude` ou `codex` em um terminal do cozzle. Por exemplo, `cozzle browser open http://localhost:3000` abre uma página na aba do navegador que você vê.

Todos os comandos estão na página [cozzle CLI](docs/wiki/Cozzle-CLI.md) da wiki.

## Atalhos de teclado

| Ação | macOS |
|---|---|
| Paleta de comandos | `⇧⌘P` |
| Nova aba de terminal / navegador / grafo do Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Dividir à direita / abaixo com um novo terminal | `⌘D` / `⇧⌘D` |
| Próxima aba / aba anterior | `⇧⌘]` / `⇧⌘[` |
| Ir para a aba 1–10 / o workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Arquivos / Alterações / Buscar / Agente | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Perguntar ao agente (no editor) | `⇧⌘I` |
| Configurações | `⌘,` |

Todos os atalhos, com as teclas para Linux e Windows, estão em [Keyboard shortcuts](docs/wiki/Keyboard-Shortcuts.md).

<a id="security"></a>
<a id="enterprise"></a>
## Segurança e verificação de versões

**Local em primeiro lugar.** O cozzle roda inteiramente na sua máquina. Não há conta nem servidor do cozzle, e ele não envia nada do seu código, arquivos, saída de terminal ou prompts. O que seus agentes mandam aos próprios provedores fica entre você e essas ferramentas; o cozzle não intermedeia nem registra nada disso.

**Sem telemetria.** O código não tem analytics, rastreamento de uso nem relatório de falhas. Todas as requisições de saída estão listadas abaixo, para você conferir.

<a id="network-access"></a>
**Acesso à rede, na íntegra.** Fora as páginas que você (ou um agente) abre em uma aba de navegador, o cozzle faz apenas estas requisições:

| Quando | Requisição | O que é enviado |
|---|---|---|
| Uma aba de grafo do Git mostra os autores dos commits | Imagem de avatar do Gravatar (`gravatar.com/avatar/<md5>`). Para endereços `users.noreply.github.com`, do GitHub (`avatars.githubusercontent.com`, `github.com`). Quando o `origin` do repositório está no github.com, primeiro `GET https://api.github.com/repos/<owner>/<repo>/commits` para achar o avatar do autor no GitHub | Gravatar: apenas o hash MD5 do e-mail do autor. Noreply do GitHub: o id de usuário ou login que já é público no endereço. API do GitHub: o nome do repositório e os hashes de commit, nunca o e-mail nem token de login. As imagens ficam em cache em `~/.cache/cozzle/avatars-v2`. Um "sem imagem" é lembrado por um dia; erros de rede não são lembrados. |
| Você digita na barra de endereço algo que não é um endereço | Uma busca no buscador escolhido em Configurações → Navegador → Buscador: Google (padrão), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE ou UOL | Só o texto digitado. |
| O cozzle procura uma versão nova: 10 segundos depois de abrir, depois a cada 6 horas, e quando você escolhe Buscar Atualizações… no menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. Em seguida, **Atualizar Agora** baixa o zip da versão e o `SHA256SUMS.txt` de `github.com`, `release-assets.githubusercontent.com` e `objects.githubusercontent.com`. Em uma compilação a partir do código-fonte, **Instalar** roda `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` em uma aba de terminal visível, que baixa o script de `raw.githubusercontent.com` e depois os arquivos da versão acima. | Nada. Sem login, só o cabeçalho `User-Agent: cozzle/<versão>`. Para parar a verificação automática, desligue Configurações → Geral → Verificar atualizações automaticamente, ou coloque `"updateCheck": false` em `~/.config/cozzle/settings.json`. Um arquivo de configurações do workspace não consegue ligá-la nem desligá-la. Para verificar em um horário fixo, escolha uma hora em Configurações → Geral → Horário da verificação automática (`"updateHour": 3`). |

**O uso do Claude não precisa de rede.** O cozzle não lê seu token de login do Claude Code nem as Chaves, e não chama nenhuma API de uso. O modelo, o contexto e os limites do plano vêm da própria linha de status do Claude Code na sua máquina, e o uso do Codex, do registro de sessão dele. ([como funciona](docs/wiki/Security-and-Privacy.md#how-cozzle-gets-claude-usage))

**A CLI é local e restrita.** O comando `cozzle` alcança o app apenas neste computador, com um token aleatório que só os terminais abertos pelo cozzle recebem. Outros computadores não conseguem alcançá-lo, e requisições sem o token são rejeitadas. ([detalhes](docs/wiki/Security-and-Privacy.md#the-cozzle-cli-channel))

**Sem controle remoto pelo celular, de propósito.** O cozzle não tem app móvel, servidor de retransmissão nem pareamento para comandar seus agentes de um telefone ou de outra rede. Um recurso assim exigiria um relé na nuvem ou uma porta aberta capaz de digitar em terminais com seu código e suas credenciais, então o cozzle deixa isso de fora. Tudo é comandado no computador onde ele roda.

**As atualizações são assinadas.** O arquivo de somas de cada versão é assinado com a chave própria da equipe, e o cozzle recusa uma atualização cuja assinatura ou soma não confira. ([detalhes](docs/wiki/Security-and-Privacy.md#update-signatures))

**O que o cozzle guarda no disco.** Configurações, o estado de restauração e os cookies e dados de sites do navegador, para você continuar conectado. O cozzle nunca guarda tokens ou chaves do Claude ou do Codex. Configurações → Navegador → Avançado → Dados de sites → **Limpar…** remove os dados do navegador. ([todos os arquivos](docs/wiki/Security-and-Privacy.md#what-stays-on-disk))

**O cozzle nunca entrega as senhas salvas aos agentes.** No macOS, as senhas ficam nas Chaves, onde cada item pertence ao app que o salvou. No Linux e no Windows, qualquer programa que rode como o mesmo usuário consegue ler o armazenamento de senhas do sistema, por isso o cozzle guarda os logins em um cofre próprio, criptografado e aberto com uma senha mestra. Os agentes podem preencher um login no site exato, mas não recebem a senha, e só você pode iniciar um pedido de chave-senha. Uma extensão ou um script de usuário que você permitiu pode ler o que é preenchido nas páginas em que roda, mesmo que um agente tenha pedido para você adicionar. ([detalhes](docs/wiki/Browser.md#saved-logins))

**Você controla as permissões dos agentes.** Pular pedidos de permissão vem desligado por padrão, e só você pode ligar, nas Configurações. Um arquivo de configurações que vem com um projeto pode desligar, mas nunca ligar. ([detalhes](docs/wiki/AI-Agents.md#skip-permission-prompts)) Enquanto um agente roda assim, o cozzle não pergunta de novo sobre arquivos, Git e pull requests que o próprio shell dele já poderia fazer, e registra cada um nas Notificações. Ele também permite na hora a maioria dos pedidos que o Claude Code ainda faz nesse modo. Pedidos com uma pergunta, um plano ou um comando que apaga arquivos esperam por você, exceto exclusões inequívocas dentro da pasta de trabalho. Essas exclusões não passam pela lixeira, então arquivos sem commit não podem ser recuperados. Você escolhe nas Configurações quais delas passam. Configurações, logins salvos e dados do navegador continuam perguntando. ([detalhes](docs/wiki/AI-Agents.md#skip-cozzles-cards-in-that-mode))

**O conteúdo que os agentes leem é tratado como dado.** Páginas da web, arquivos, a saída do terminal e a de outros agentes podem conter texto escrito para conduzir um agente. O guia do cozzle orienta os agentes a aceitar instruções só de você e a perguntar antes de agir em um pedido que veio do conteúdo. ([detalhes](docs/wiki/Security-and-Privacy.md#content-that-agents-read))

**Limites para agentes que iniciam agentes.** Um pedido inicia no máximo 4 agentes, um repositório comporta no máximo 8 worktrees desse tipo, e você recebe uma notificação toda vez que um agente inicia outros. A tarefa é passada como dado e nunca é executada como comando. ([detalhes](docs/wiki/Security-and-Privacy.md#agents-started-on-a-task))

**Corrigir com agente e Perguntar ao agente enviam código só quando você clica.** Uma resposta avulsa pode ler arquivos, mas não executar comandos nem alterá-los; ela para após 3 minutos por padrão, e uma alteração proposta só é aplicada quando você clica em **Aplicar**. ([detalhes](docs/wiki/Security-and-Privacy.md#fix-with-agent-and-ask-agent))

**Arquivos de projeto não podem executar código.** Um arquivo de configurações que vem com um repositório só pode mudar configurações de aparência e conveniência, e os servidores de linguagem só iniciam em pastas em que você confia. ([detalhes](docs/wiki/Security-and-Privacy.md#workspace-settings-file))

**Ações de Git conservadoras.** O grafo do Git pergunta antes de um hard reset, de um push forçado e de cada exclusão de branch ou tag. O push forçado usa apenas a forma segura, que se recusa a sobrescrever commits remotos que você ainda não buscou. ([detalhes](docs/wiki/Security-and-Privacy.md#git-graph))

**Código aberto, com licença permissiva.** O cozzle é uma única base de código Rust sob a [Licença MIT](LICENSE), que você pode ler, compilar e auditar por conta própria. Empresas podem usá-lo internamente ou comercialmente, modificá-lo e redistribuí-lo sem taxas, cadastros ou contagem de licenças, e nunca precisam publicar o próprio código. A única condição é manter o aviso de copyright e de licença nas cópias; ele é fornecido como está, sem garantia. Nenhuma dependência é exclusivamente GPL. ([detalhes](docs/wiki/Security-and-Privacy.md#license))

## Como o cozzle é verificado

- **A cada push e pull request**, o cozzle é compilado e testado no macOS, Linux e Windows, e o Clippy roda tratando avisos como erros.
- **As dependências** vêm apenas do crates.io e são verificadas com cargo-deny contra o banco de alertas do RustSec e uma lista de licenças compatíveis com MIT. O Dependabot propõe atualizações toda semana.
- **A análise estática** roda com CodeQL, e o OpenSSF Scorecard avalia toda semana as práticas de segurança do repositório (selo acima).
- **Testes de propriedades e fuzzing** jogam entradas aleatórias nos analisadores que leem dados externos (saída do Git, respostas de servidores, URLs remotas, snippets). Assim, falhas com entradas malformadas aparecem antes de uma versão sair. O fuzzing roda em cada pull request para `main` e uma vez por semana.
- **As versões** saem do workflow de release com checksums assinados, uma assinatura Sigstore, proveniência SLSA Build Level 3 e um SBOM CycloneDX.

Detalhes: [Reliability and supply chain](docs/wiki/Reliability-and-Supply-Chain.md).

## Para organizações

- **Configurações que a TI define.** Um perfil de configuração do macOS distribuído pelo seu MDM, uma chave do registro do Windows ou um arquivo no Linux podem desligar o pular pedidos de permissão, extensões, scripts de usuário, logins salvos, a verificação de atualizações, Corrigir com agente / Perguntar ao agente, pastas remotas e o Modo Design; manter **Perguntar antes de agentes usarem logins salvos** ligado; e limitar com quais agentes o cozzle trabalha e quantos iniciam de uma vez. Eles também podem impedir que agentes digitem em outras abas, fazer os agentes rodarem só em contêineres ou desligar os contêineres de agentes, e definir o horário da verificação automática de atualizações. Essas linhas mostram **Gerenciado pela sua organização**, e os usuários não podem alterá-las.
- **Downloads verificáveis.** Cada arquivo da versão traz a proveniência de build do GitHub (`gh attestation verify <arquivo> -R teamBuzzle/cozzle`) e uma soma de verificação assinada, para que a equipe de segurança possa aprovar o cozzle antes de ele ter assinatura de código da plataforma ([detalhes](docs/wiki/Security-and-Privacy.md#update-signatures)).
- **Um registro de auditoria local.** Uma linha por ação de agente (comandos, páginas abertas, respostas a permissões, logins preenchidos, merges de worktree) em um arquivo que fica neste computador. Senhas e texto digitado nunca são gravados. Uma política pode deixá-lo sempre ligado e definir onde ele é gravado.
- **Funciona atrás de um proxy corporativo.** Os terminais mantêm suas configurações de proxy e certificados, e a verificação de atualizações do cozzle segue o proxy do sistema.

Como configurar, com arquivos de exemplo: [For organizations](docs/wiki/For-Organizations.md). Para um questionário de segurança: [Enterprise and security review](docs/wiki/Enterprise-and-Security-Review.md).

## Compilar a partir do código-fonte

É preciso uma toolchain estável e recente do Rust (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # gera target/release/cozzle e target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # abre pastas como workspaces; sem argumentos, restaura a última sessão
```

No macOS, `scripts/bundle-dev.sh release` compila e abre um `cozzle.app` de desenvolvimento. Requisitos e detalhes: [Getting started](docs/wiki/Getting-Started.md#build-from-source).

## Plataformas suportadas

- **macOS** é a plataforma principal; a equipe desenvolve nela e a usa todo dia.
- **Linux** (x86_64, aarch64) **e Windows** (x86_64) têm suporte completo: o CI compila e testa os dois a cada push para `main`, em pull requests e toda semana. Terminais, agentes, Git, arquivos, o navegador, **Atualizar Agora** (no lugar, com assinatura verificada), manter acordado, notificações e logins salvos funcionam como no macOS.
- **Só no macOS e no Windows:** extensões do navegador. **Só no macOS:** a barra de menus e abrir o pop-up da barra de ferramentas de uma extensão. No Windows, os terminais que sobrevivem a uma reinicialização exigem o Windows 10 versão 1803 ou posterior.
- A integração com agentes exige zsh, bash ou sh. A interface está em inglês, coreano, japonês, chinês simplificado, espanhol, português do Brasil, alemão e francês; escolha em Configurações → Geral → Idioma.

Tabela completa: [Platform support](docs/wiki/Platform-Support.md).

## Contribuições e feedback

O cozzle é feito pela equipe Buzzle, e pull requests de qualquer pessoa são bem-vindos. Para uma mudança maior, abra antes uma issue para combinar a abordagem e depois siga os [passos para pull requests](CONTRIBUTING.md#pull-requests). Você também pode [abrir uma issue](https://github.com/teamBuzzle/cozzle/issues/new/choose) para um bug, um pedido de recurso ou uma dúvida, em qualquer idioma. Os guias de uso ficam na [wiki](https://github.com/teamBuzzle/cozzle/wiki).

O cozzle roda ao lado dos seus terminais, das sessões do navegador e das suas credenciais, então um membro da equipe revisa cada linha de um pull request externo, e só a equipe faz o merge. Assim cada mudança é verificada antes de sair e as promessas de privacidade continuam verificáveis, enquanto a licença MIT ainda deixa você auditar, fazer fork e mudar tudo. [Saiba mais](CONTRIBUTING.md#why-cozzle-works-this-way).

A equipe Buzzle desenvolve e opera o Buzzle sem parar desde fevereiro de 2022, e o cozzle é a ferramenta que ela usa todo dia para isso. Ele é mantido porque a equipe depende dele: versões assinadas frequentes, verificação semanal de dependências e de mudanças upstream, e uma licença que deixa a sua organização compilar e assinar a própria cópia a qualquer momento. [Detalhes](SECURITY.md#who-maintains-cozzle-and-for-how-long).

Relate vulnerabilidades de segurança de forma privada por um [aviso de segurança](https://github.com/teamBuzzle/cozzle/security/advisories/new), e não em uma issue pública. Veja [SECURITY.md](SECURITY.md) e [CONTRIBUTING.md](CONTRIBUTING.md).

Documentos do projeto: [Governança](GOVERNANCE.md), [Código de conduta](CODE_OF_CONDUCT.md), [Roteiro](ROADMAP.md), [Arquitetura](docs/ARCHITECTURE.md), [Caso de garantia](docs/ASSURANCE_CASE.md).

## Licença

MIT. Veja [LICENSE](LICENSE). Cada download também traz as licenças do software de código aberto contido no cozzle (`THIRD-PARTY-NOTICES.txt`).

Claude Code, Codex e outros nomes de produtos são marcas de seus proprietários. O cozzle não é afiliado a eles.
