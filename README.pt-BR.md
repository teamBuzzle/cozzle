[English](README.md) | [한국어](README.ko.md) | [日本語](README.ja.md) | [简体中文](README.zh-CN.md) | [Español](README.es.md) | [Français](README.fr.md) | [Deutsch](README.de.md) | **Português (Brasil)**

<p align="center"><img src="assets/icon/cozzle-512.png" width="96" alt="Ícone do cozzle"></p>

# cozzle

O cozzle é um ambiente de desenvolvimento agêntico (ADE, Agentic Development Environment): uma única janela nativa em que você e seus agentes de programação (Claude Code e Codex) compartilham terminais, um navegador, o histórico do Git e os arquivos. É desenvolvido pelo time Buzzle em Rust com [gpui](https://www.gpui.rs/).

<p align="center"><img src="assets/screenshots/agent-demo.gif" alt="Um agente marca um botão que transborda na página, corrige e confere"></p>

## Destaques

- **Os agentes usam o navegador que você vê.** Claude Code e Codex abrem páginas, clicam, preenchem formulários, leem o console e a rede e desenham caixas e rótulos na página, tudo na aba do navegador que está na sua frente.
- **Um git worktree por agente.** Inicie Claude Code, Codex ou um terminal no próprio worktree pela barra lateral e traga o trabalho de volta com **Mesclar e fechar worktree**. Os agentes fazem o mesmo com `cozzle worktree`.
- **Feito para rodar vários agentes.** Divida a visualização em painéis. A aba de um agente que espera por você ganha uma borda amarela, as abas mostram quantas notificações não lidas têm e **Pendentes** fica no topo das Notificações.
- **Responda a pedidos de permissão sem procurar o terminal.** Pedidos de permissão e perguntas do Claude Code aparecem em um cartão; clique em **Permitir**, **Negar** ou em uma opção, ou use os botões da notificação do sistema.
- **As sessões voltam.** Reabra o cozzle e seus workspaces, abas, painéis e endereços do navegador voltam, e os agentes continuam de onde pararam (`claude --resume`, `codex resume`). Saia com **Continuar em segundo plano** e os terminais continuam rodando.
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

Linux (x86_64 e aarch64; glibc 2.39 ou mais recente, como Ubuntu 24.04, com WebKitGTK 4.1): o mesmo comando coloca `cozzle` e `cozzle-cli` em `~/.local/bin` e uma entrada de menu em `~/.local/share/applications`. Para atualizar, rode-o de novo; no Linux o cartão de atualização oferece **Baixar** para o novo `.tar.gz`.

Windows (x86_64): baixe `cozzle-<versão>-windows-x86_64.zip` em [Releases](https://github.com/teamBuzzle/cozzle/releases), descompacte e rode `cozzle.exe`. Os binários não têm assinatura de código, então o SmartScreen pode avisar na primeira execução (Mais informações → Executar assim mesmo).

## Recursos

**Agentes em paralelo** ([detalhes](docs/wiki/Workspaces-and-Tabs.md))
- Abra várias pastas de projeto como workspaces. Cada workspace tem suas próprias abas: terminal, navegador, grafo do Git e editor de arquivos.
- Um git worktree por agente: clique com o botão direito no workspace de um repositório → **Novo worktree: Claude Code**, **Novo worktree: Codex** ou **Novo worktree: Terminal**. O worktree abre como workspace abaixo do repositório e mostra o branch e as alterações não commitadas. **Mesclar e fechar worktree** mescla o branch no branch atual do repositório, remove o worktree e apaga o branch; nada é forçado e, havendo conflitos, ele para e abre o grafo do Git. Os agentes usam `cozzle worktree new|list|merge|remove`.
- Visualização dividida: o centro de cada workspace se divide em painéis, cada um com sua barra de abas. `⌘D` / `⇧⌘D` abrem um terminal à direita ou abaixo, `⌥⌘←` / `⌥⌘→` alternam entre painéis, `⌘\` divide ou une a visualização, e arrastar uma aba até a borda de um painel o divide daquele lado.
- A paleta de comandos (`⇧⌘P`) executa qualquer ação pelo nome.

**Agentes e avisos** ([detalhes](docs/wiki/AI-Agents.md))
- Ao rodar `claude` ou `codex` em um terminal do cozzle (zsh, bash ou sh), o cozzle passa ao agente o guia da CLI do cozzle (uma nota curta e um plugin com a skill `cozzle` via `--plugin-dir` no Claude Code; uma nota curta em `developer_instructions` no Codex, com a skill instalável nas Configurações), para que ele saiba que pode controlar o navegador, os terminais e o editor. Subcomandos como `claude mcp` ou `codex login` não são alterados.
- A linha de cada agente na barra lateral mostra o branch e o estado: **Trabalhando**, **Aguardando Resposta** ou **Concluído**. Uma aba que espera por você fica com borda amarela até você olhar para ela.
- Notificações: um turno do Claude Code concluído (com a primeira linha da última resposta), pedidos de permissão, notificações do terminal e `cozzle notify` dos agentes. Para abas que você não está vendo, também viram notificações do sistema. Cada aba mostra as não lidas, e **Pendentes** reúne no topo os pedidos em aberto.
- Cartão de permissão: quando o Claude Code pede uma permissão, faz uma pergunta ou pede aprovação de um plano, um cartão mostra o comando, o arquivo ou as opções. **Permitir**, **Permitir na sessão**, **Negar** ou uma opção são respondidos por você naquele terminal. No macOS, a própria notificação tem **Permitir** e **Negar**.
- Subagentes e equipes de agentes: os subagentes (a ferramenta Agent do Claude Code, `spawn_agent` do Codex) aparecem abaixo da aba que os iniciou; clique em um para abrir o log ao vivo, somente leitura, em um painel ao lado do agente principal. Os colegas de uma equipe de agentes abrem como abas de terminal ao lado do agente principal em vez de painéis do tmux.
- A barra de status mostra o modelo de cada agente em execução, o contexto restante e os limites do plano (5 horas, semanal, semanal por modelo e uso extra).
- O painel Agente mostra a configuração do Claude Code e do Codex no workspace (CLAUDE.md, AGENTS.md, skills, regras, comandos, agentes, MCP, plugins) e, na aba Sessões, as sessões recentes para retomar.
- Outros agentes de terminal (Gemini CLI, GitHub Copilot CLI, Qwen Code, Goose, Amp, Cursor CLI, Kiro CLI, Aider, Crush, OpenCode) ganham nome na aba, Trabalhando e Aguardando a partir das próprias notificações ou do sino, e restauração de sessão quando a documentam ([detalhes](docs/wiki/AI-Agents.md#other-terminal-agents)).
- Restauração de sessão: feche e reabra o cozzle e seus workspaces, abas, painéis e endereços do navegador voltam; as sessões de agentes que estavam rodando continuam (`claude --resume`, `codex resume`).
- Manter acordado: enquanto um agente trabalha, o cozzle impede que a máquina entre em repouso (`caffeinate` no macOS, `systemd-inhibit` no Linux). Pode ser desativado.
- Pular confirmações de permissão: uma chave que inicia o Claude Code com `--permission-mode bypassPermissions` e o Codex com `--dangerously-bypass-approvals-and-sandbox`. **Vem desativada por padrão**; ative em Configurações. Só vale para comandos digitados no terminal (veja [Por que empresas podem confiar no cozzle](#enterprise)).

**Terminal** ([detalhes](docs/wiki/Terminal.md))
- As abas de terminal rodam no motor de terminal Ghostty (via `gpui-cn`) e podem usar a fonte e as cores da sua configuração do Ghostty.
- Os terminais rodam em um pequeno host em segundo plano, então shells e agentes continuam rodando quando o cozzle reinicia para uma atualização. Se você sair enquanto agentes trabalham, o cozzle pergunta: **Encerrar tudo e sair** ou **Continuar em segundo plano**.
- Busca no terminal (`⌘F`), tamanho de fonte ajustável e as teclas de edição de linha do macOS (`⌘←`, `⌘→`, `⌘⌫`, `⌥←`, `⌥→`, `⌥⌫`) convertidas no que o shell entende.

**Navegador** ([detalhes](docs/wiki/Browser.md))
- As abas de navegador usam a visualização web do sistema operacional (WKWebView no macOS). Entre uma vez e todas as abas continuam conectadas.
- A barra de endereço abre endereços web, arquivos locais (`/caminho`, `~/caminho`, `file:///…`) e buscas no buscador escolhido nas Configurações.
- Tamanhos de tela predefinidos: ajustar, celular 390×844, tablet 820×1180, PC 1440×900, TV 1920×1080.
- Inspetor web, além de console, rede, armazenamento, cookies e desempenho, que os agentes podem consultar.
- Os agentes podem desenhar caixas, destaques, setas e rótulos sobre a página para mostrar do que estão falando. Os desenhos não bloqueiam cliques e acompanham a rolagem.
- Logins salvos guardam a senha só nas Chaves do macOS; os agentes podem preenchê-los no site exato, mas nunca veem a senha. Extensões (macOS 15.4 ou posterior) e scripts de usuário só são instalados por você.

**Git** ([detalhes](docs/wiki/Git-Graph.md))
- Aba do grafo do Git: faixas de commits, colunas de branches e tags, busca e detalhes do commit. Uma barra de ferramentas para fetch, pull, push, branch e stash, e menus de contexto para checkout, criar branches e tags, cherry-pick, revert, merge, rebase, squash, descartar commits, editar mensagens e comparar commits.
- Conflitos: uma barra mostra a operação e os arquivos em conflito, com **Aceitar atual**, **Aceitar recebido** e **Aceitar ambos** por arquivo ou por conflito. Operações destrutivas (hard reset, push forçado, apagar um branch ou tag) pedem confirmação antes de rodar.
- Painel Controle de código-fonte: alterações por repositório, stage, unstage e descarte, commit (`⌘↩`), **Commit e enviar**, **Commit e sincronizar** e emenda do último commit.
- Avatares dos autores no grafo (veja em [Acesso à rede](#network-access) exatamente o que é enviado).

**Arquivos e busca** ([detalhes](docs/wiki/Side-Panels.md))
- Árvore de arquivos com o status do Git e um menu de contexto para criar, renomear, mover, copiar e apagar (para a Lixeira) dentro do workspace.
- **IA editando**, abaixo da árvore, lista os arquivos que o Claude Code ou o Codex acabaram de editar.
- Abas de editor com realce de sintaxe para Rust, TypeScript/TSX, JavaScript, Python, Go, HTML, CSS, JSON, TOML, YAML, Markdown e Bash, e servidores de linguagem (autocompletar, ir para a definição, marcação de erros) nas pastas em que você confia. Salve com `⌘S`.
- Painel de busca: maiúsculas/minúsculas, palavra inteira e expressões regulares, globs para incluir e excluir e substituição em todo o workspace (arquivos rastreados e não rastreados, também fora do Git).

**Privacidade**: tudo roda na sua máquina, sem telemetria. Cada requisição de rede do cozzle está listada em [Por que empresas podem confiar no cozzle](#enterprise).

**Agentes em paralelo com worktrees**
- Clique com o botão direito em um repositório e escolha **Testar com vários agentes…** (ou rode `cozzle worktree new --agent claude --count 3 --prompt "<tarefa>"`): cada agente ganha seu próprio git worktree e branch e começa na mesma tarefa.
- **Comparar lado a lado** mostra uma coluna por worktree com as alterações desde o branch base e uma prévia do servidor de desenvolvimento; **Pegar este arquivo** copia um único arquivo.
- **Mesclar este e fechar os outros** mantém o vencedor. Até 4 agentes por execução e 8 por repositório; nada é forçado.

## CLI do cozzle para agentes

Dentro de um terminal do cozzle, o comando `cozzle` controla o app. Os agentes recebem o guia completo automaticamente ([`src/agent_guide.md`](src/agent_guide.md)); você pode exibi-lo com `cozzle guide`.

```sh
cozzle browser open http://localhost:3000   # abre na aba de navegador compartilhada e espera carregar
cozzle browser snapshot                     # elementos clicáveis com refs (e1, e2, ...)
cozzle browser click e3
cozzle browser fill e5 "hello@example.com"
cozzle browser draw box e7 --label "Este botão está vazando"
cozzle browser console                      # saída do console e erros de JS
cozzle tab new terminal --name dev --run "pnpm dev"
cozzle tab read 4 --lines 40
cozzle open src/main.rs --line 42           # mostra um arquivo em uma aba de edição
cozzle notify "Pronto" "Os testes passaram"
```

A saída é [TOON](https://github.com/toon-format/toon), uma notação compacta de JSON que economiza tokens. Erros vão para o stderr com código de saída 1. Por exemplo, `cozzle tab list` imprime:

```
[2]{id,workspace,kind,title,cwd,active}:
  3,1,terminal,zsh,/Users/me/app,true
  4,1,browser,"localhost:3000",/Users/me/app,false
```

## Atalhos de teclado

| Ação | macOS |
|---|---|
| Paleta de comandos | `⇧⌘P` |
| Nova aba de terminal / navegador / grafo do Git | `⌘T` / `⇧⌘B` / `⇧⌘H` |
| Fechar / renomear aba | `⌘W` / `F2` |
| Dividir à direita / abaixo com um novo terminal | `⌘D` / `⇧⌘D` |
| Dividir ou unir painéis / painel anterior ou seguinte | `⌘\` / `⌥⌘←`, `⌥⌘→` |
| Próxima aba / aba anterior | `⇧⌘]` / `⇧⌘[` (também `⌃⇥` / `⌃⇧⇥`) |
| Ir para a aba 1–10 / workspace 1–10 | `⌘1`…`⌘0` / `⌥1`…`⌥0` |
| Novo workspace / fechar | `⌘N` / `⇧⌘W` |
| Mostrar/ocultar barra lateral esquerda / painel direito | `⌘B` / `⌥⌘B` |
| Arquivos / Controle de versão / Busca / Agente | `⇧⌘E` / `⇧⌘G` / `⇧⌘F` / `⇧⌘S` |
| Notificações / limpar todas | `⇧⌘N` / `⌥⌘K` |
| Configurações | `⌘,` |
| Commit / push | `⌘↩` / `⌥⌘P` |
| Navegador: barra de endereço / recarregar / voltar / avançar | `⌘L` / `⌘R` / `⌘[` / `⌘]` |
| Navegador: alternar tamanho de tela | `⇧⌘M` |
| Salvar arquivo | `⌘S` |
| Buscar no terminal / próximo ou anterior resultado da busca | `⌘F` / `F4`, `⇧F4` |

Duplicar Aba fica na paleta de comandos.

No Linux e no Windows, `⌘` vira `Ctrl`, e as teclas de letra ganham um modificador extra para que atalhos do shell como `Ctrl+W` e `Ctrl+L` continuem funcionando. O painel de Configurações mostra as teclas exatas do seu sistema.

<a id="enterprise"></a>
## Por que empresas podem confiar no cozzle

**Local em primeiro lugar.** O cozzle roda inteiramente na sua máquina. Não há conta nem servidor do cozzle, e ele não envia seu código, arquivos, saída de terminal ou prompts para lugar nenhum. O que seus agentes enviam aos próprios provedores fica entre você e essas ferramentas; o cozzle não intermedeia nem registra nada disso.

**Sem telemetria.** O código do cozzle não tem analytics, rastreamento de uso nem relatório de falhas. Você mesmo pode conferir: todas as requisições de saída estão listadas abaixo.

<a id="network-access"></a>
**Acesso à rede, na íntegra.** Fora as páginas que você (ou um agente) abre em uma aba de navegador, o cozzle faz apenas estas requisições:

| Quando | Requisição | O que é enviado |
|---|---|---|
| Uma aba de grafo do Git mostra os autores dos commits | Imagem de avatar do Gravatar (`gravatar.com/avatar/<md5>`). Para endereços `users.noreply.github.com`, do GitHub (`avatars.githubusercontent.com`, `github.com`). Quando o `origin` do repositório está no github.com, primeiro `GET https://api.github.com/repos/<owner>/<repo>/commits` para achar o avatar do autor no GitHub | Gravatar: apenas o hash MD5 do e-mail do autor. Noreply do GitHub: o id de usuário ou login que já é público no endereço. API do GitHub: o nome do repositório e os hashes de commit, nunca o e-mail nem token de login. As imagens ficam em cache em `~/.cache/cozzle/avatars`. Um "sem imagem" é lembrado por um dia; erros de rede não são lembrados. |
| Você digita na barra de endereço algo que não é um endereço | Busca no buscador escolhido em Ajustes → Navegador → Buscador: Google (padrão), Bing, DuckDuckGo, Naver, Daum, Nate, Yahoo! JAPAN, Baidu, Qwant, WEB.DE ou UOL | Só o texto digitado |
| O cozzle procura uma versão nova: 10 segundos depois de abrir, depois a cada 6 horas, e quando você escolhe "업데이트 확인…" (Procurar atualizações) no menu | `GET https://api.github.com/repos/teamBuzzle/cozzle/releases/latest`. **Atualizar agora** baixa então o zip da versão e o `SHA256SUMS.txt` de `github.com`, `release-assets.githubusercontent.com` e `objects.githubusercontent.com`. Em uma compilação a partir do código-fonte, **Instalar** executa `curl -fsSL https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh \| sh` em uma aba de terminal visível, que baixa o script de `raw.githubusercontent.com` e depois os arquivos da versão acima. | Nada. Sem credenciais, só o cabeçalho `User-Agent: cozzle/<versão>`. Para parar a verificação automática, desligue Configurações → Geral → "업데이트 자동 확인" (Procurar atualizações automaticamente), ou coloque `"updateCheck": false` em `~/.config/cozzle/settings.json`. Um arquivo de configurações do workspace não consegue ligá-la nem desligá-la. |

**O uso do Claude não precisa de rede.** O cozzle não lê seu token de login do Claude Code nem o Keychain, e não chama nenhuma API de uso. Quando você roda `claude` em um terminal do cozzle, o cozzle adiciona `--settings` para que o comando da linha de status seja `cozzle-cli statusline`. Esse comando salva o JSON da linha de status enviado pelo Claude Code (modelo, contexto, limites do plano) em `${XDG_STATE_HOME:-~/.local/state}/cozzle/agents/<session_id>.json` (modo 0600; arquivos com mais de 7 dias são apagados). Depois ele roda o seu próprio comando de linha de status, mas só um definido na política gerenciada ou no seu `~/.claude/settings.json`, nunca um do `.claude/settings*.json` de um projeto. O uso do Codex é lido do registro de sessão do Codex.

**A CLI é local e restrita.** Ao iniciar, o cozzle escuta apenas em `127.0.0.1`, numa porta livre aleatória, e gera um token aleatório de 48 caracteres a partir da fonte de aleatoriedade do sistema. O endereço e o token são entregues só aos terminais que o cozzle abre, por variáveis de ambiente. Requisições sem o token correto são recusadas, e o tamanho das requisições é limitado. O link `cozzle` fica em um diretório exclusivo do usuário com permissão `0700`, não em uma pasta temporária compartilhada.

**O que o cozzle guarda no disco.** Configurações e o estado de restauração ficam em `~/.config/cozzle/` (`settings.json`, `session.json`, extensões e scripts de usuário instalados). O cozzle nunca grava seus tokens do Claude ou do Codex nem chaves. Dos logins salvos no navegador, só o site, o usuário e a nota ficam em `~/.config/cozzle/logins.json`; as senhas e os segredos de verificação em duas etapas vão apenas para o Keychain do macOS, como itens do próprio cozzle com o nome de serviço `Cozzle Browser Login`. Como qualquer navegador, a aba de navegador mantém cookies e dados dos sites para você continuar conectado: no armazenamento do web view do sistema operacional e, apenas para cookies de sessão, em `~/.config/cozzle/browser-session-cookies.plist` (legível só por você, modo 600). Configurações → Navegador → Avançado → Dados de sites → "Limpar…" remove os dois. Avatares ficam em cache em `~/.cache/cozzle/avatars`.

**Você controla as permissões dos agentes.** Pular confirmações de permissão vem desativado por padrão. Para pular aprovações, ligue a chave em Configurações ou defina `"bypassPermissions": true` em `~/.config/cozzle/settings.json`. Isso vale a partir do próximo início do Claude Code ou do Codex, e só para comandos digitados no terminal (não para `claude -p` ou `codex exec` executados por um agente). As flags que você passa por conta própria sempre têm prioridade.

**Ações de Git conservadoras.** O grafo do Git pede confirmação antes de um reset hard, de um push forçado e de qualquer exclusão de branch ou tag. O push forçado usa só `--force-with-lease`, e ao excluir uma branch não mesclada ele avisa que os commits dela serão perdidos. Nomes de branch, tag ou digitados que começam com `-` são recusados, para que o Git não os leia como opções.

**Código aberto e auditável.** O cozzle usa a licença MIT. O app inteiro é uma única base de código em Rust que você pode ler, compilar e auditar.

**Licença permissiva, sem amarras para uso empresarial.** O cozzle é distribuído sob a [licença MIT](LICENSE). Empresas podem usá-lo interna ou comercialmente, modificá-lo e redistribuí-lo sem taxas, cadastro ou limite de usuários. Não há copyleft: usar o cozzle ou adaptá-lo para sua equipe nunca obriga você a publicar seu próprio código. A única condição é manter o aviso de copyright e de licença nas cópias do cozzle. Como todo software MIT, ele é fornecido como está, sem garantia. As dependências Rust também usam licenças permissivas (MIT, Apache-2.0, BSD, ISC, Zlib e similares); algumas poucas usam MPL-2.0, que só se aplica a alterações nesses arquivos, e nenhuma é apenas GPL. Você pode listá-las com `cargo metadata`.

## Compilar a partir do código-fonte

É preciso uma toolchain estável e recente do Rust (edition 2024).

```sh
git clone https://github.com/teamBuzzle/cozzle.git
cd cozzle
cargo build --release                        # gera target/release/cozzle e target/release/cozzle-cli
./target/release/cozzle <folder> [<folder> ...]   # abre pastas como workspaces; sem argumentos, restaura a última sessão
```

Pacote de app para macOS:

```sh
cargo install cargo-bundle
cargo bundle --release                       # target/release/bundle/osx/cozzle.app
cp target/release/cozzle-cli target/release/bundle/osx/cozzle.app/Contents/MacOS/
```

A CLI `cozzle` só fica disponível nos terminais do cozzle quando o `cozzle-cli` está ao lado do executável do app; por isso a etapa de cópia.

## Plataformas suportadas

- **macOS**: a plataforma principal. O cozzle é desenvolvido e usado diariamente no macOS.
- **Linux e Windows**: as versões publicadas incluem um tarball para Linux (x86_64, aarch64) e um zip para Windows (x86_64), mas esses builds ainda não são testados com regularidade e alguns recursos existem só no macOS (por exemplo, preencher logins salvos do navegador ou substituir o app no lugar ao atualizar). A integração com agentes exige zsh, bash ou sh.
- A interface está disponível em português do Brasil, inglês, coreano, japonês, chinês simplificado, espanhol, alemão e francês. Escolha em Ajustes → Geral → Idioma; por padrão, segue o idioma do sistema.

## Contribuições / Feedback

O cozzle é desenvolvido pelo time Buzzle, e pull requests de fora do time não são aceitos (são fechados automaticamente). A forma de ajudar é pelas issues: [abra uma](https://github.com/teamBuzzle/cozzle/issues/new/choose) como relato de bug, pedido de recurso ou dúvida. As dúvidas podem ser escritas em qualquer idioma. Os guias de uso ficam na [wiki](https://github.com/teamBuzzle/cozzle/wiki).

Relate vulnerabilidades de segurança de forma privada por um [aviso de segurança](https://github.com/teamBuzzle/cozzle/security/advisories/new), e não em uma issue pública. Veja [SECURITY.md](SECURITY.md) e [CONTRIBUTING.md](CONTRIBUTING.md).

## Licença

MIT. Veja [LICENSE](LICENSE).
