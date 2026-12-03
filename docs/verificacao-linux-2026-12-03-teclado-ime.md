# Verificação de teclas mortas, Compose e IME no Linux — 2026-12-03 (item 4e)

Continuação de [verificacao-linux-2026-12-03.md](verificacao-linux-2026-12-03.md). Aqui estão as teclas mortas, o `Compose` e o método de entrada (IME) no **X11**, o único dos dois caminhos que deu para exercitar nesta máquina. O Wayland (`text-input-v3`) **não foi feito** (ver "O que ficou sem verificar").

**Isto não é o teclado de ninguém.** O teclado é virtual (`xdotool` num Xephyr de rascunho); não há ABNT2 físico.

**Máquina:** a mesma das rodadas anteriores (Debian 13, i7-4700MQ, Haswell, Intel HD 4600), com o app desenhando em software.

## Como foi montado

- **X:** `Xephyr` em `:22` (800×600), aninhado no Xwayland do KWin virtual da rodada anterior (nunca no `:0` do dono), `XDG_RUNTIME_DIR=/tmp/xdg-verif-ime` (700, apagado no fim), `HOME` e `XDG_*` de rascunho, `dbus-daemon` próprio. **Teclado:** `xdotool` (global); layout `us` com `compose:ralt`. Captura por `import -window root`. As teclas mortas foram mandadas por **keysym** (`dead_acute`, `dead_tilde`, `dead_circumflex`, `Multi_key`): o keysym `apostrophe` dá um `'` cru, não uma tecla morta.
- **IME:** um `ibus-daemon --xim` e um `fcitx5` **de rascunho**, cada um com `HOME`/`XDG_CONFIG_HOME` próprios (o arquivo do endereço do `ibus` mora no rascunho, não em `~/.config/ibus`), sem `--replace`. O app sobe com `XMODIFIERS=@im=ibus` (ou `fcitx`), `GTK_IM_MODULE` e `QT_IM_MODULE` vazios, para o `winit` falar XIM.
- **Binário:** `--release`, sem instrumentação. Linha de base ("antes"): o binário já construído em `target/ssh-verif`; com a correção: `target/mosaico-verif`.

## Resultado

| # | O que | Resultado | Evidência |
|---|---|---|---|
| 1 | **Teclas mortas e `Compose` no terminal (X11):** `dead_acute`+`a` (á), `dead_tilde`+`a` (ã), `dead_grave`+`e` (è), `dead_diaeresis`+`u` (ü), `dead_circumflex`+`o` (ô), `Multi_key` `'` `c` (ç), `Multi_key` `'` `e` (é): chegam ao PTY como UTF-8 (`cat -v` mostra `M-CM-!` para á etc.) | **Passou** | `shots/02-deadkeys.png`, `shots/03-deadkeys-real.png`, `shots/04-compose.png` |
| 2 | **Texto composto num campo de texto em foco** (busca, renomear aba): com a linha de base, o á/ã/ç **vai para o terminal e não para o campo**, e o campo só recebe as letras sem composição | **Defeito do app** (ver abaixo) | `shots/05-search-field.png`, `shots/06-rename-field.png`, `shots/07-search-mixed.png` |
| 2 | Mesmo cenário com a correção: na busca, `dead_acute`+`a`, `dead_tilde`+`o`, `Multi_key` `'` `e` dão `áõé` e a letra comum seguinte (`x`) entra depois; no renomear da aba, `dead_circumflex`+`o` dá `ô` e vira o título | **Passou** | `shots/21-search-fix2.png`, `shots/22-pty-rename-fix2.png` |
| 2 | Com a correção e **nenhum campo aberto**, o texto composto continua indo ao PTY (`echo á` imprime `á`) | **Passou** | `shots/25-pty.png` |
| 3 | **IME com texto em edição (preedit):** `ibus` com o motor `anthy` e `fcitx5` com `mozc`, ambos de rascunho, digitando `nihon` | **Não verificável aqui**: os dois sobem e anunciam o servidor XIM, mas **nenhum compõe nem num cliente XIM simples** (`xev`); chegam as letras cruas (`n`, `i`, `h`, `o`, `n`) | `shots/10-ibus-start.png`, `shots/11-ibus-preedit.png`, `shots/12-ibus-preedit2.png`, `shots/20-fcitx-xev.png`, `out/xev.log`, `out/xev2.log` |

## Defeito achado e corrigido

**No X11, o texto composto (tecla morta, `Compose`, resultado de IME) ia sempre ao PTY, mesmo com um campo de texto do app em foco.** O `winit` com XIM entrega esse resultado como `Ime::Commit(texto)`, não como `KeyboardInput.text`, e o app escrevia o `Commit` direto no terminal, antes e **fora** da cadeia de captura de teclado que `dispatch_keyboard_input` percorre (menu de campo, diálogo, menus de contexto, editor de grupo, mover para grupo/janela, seletor de sessão, popover de aparelhos, renomear, busca, ações, terminal). Resultado, visto na busca (`shots/07-search-mixed.png`: o campo tem só "xy" e o texto composto está no shell, por baixo): digitar "ação" colocava "a" e "o" no campo e "ç" e "ã" no shell. **Pela leitura do código, e não visto:** o mesmo valia para o campo mascarado do diálogo de senha e, com o gerenciador de tarefas aberto, o `Commit` ainda chegava ao PTY, que o ADR-0095 diz que nunca recebe teclado.

A correção (`crates/porecatu-ui/src/lib.rs`, `WindowState::commit_text_to_capture` e o braço `WindowEvent::Ime(Ime::Commit)`): o `Commit` passa primeiro pela mesma ordem de captura, por caracter, pelas mesmas funções de texto de cada campo (`edit_field_key`, `apply_secret_key`, o seletor), e só vai ao PTY se nenhum modo de captura o consumiu e o gerenciador de tarefas está fechado. Verificado ao vivo, linha de base contra correção (tabela acima). **Sem teste automatizado:** o caminho depende de `Ime::Commit` do `winit` e de `WindowState`, que não se monta sem janela; a cobertura é a verificação ao vivo.

## Limites do que foi provado

- **Só a busca e o renomear da aba** foram vistos ao vivo com a correção. O editor de grupo, o seletor de sessões, o campo do diálogo de senha e os campos das janelas de **configurações** e de **editor de perfil** não foram exercitados com tecla morta. Os dois últimos são janelas com campo próprio e não habilitam o IME (`set_ime_allowed` só é chamado nas janelas de terminal): **a tecla morta nesses campos é uma lacuna não verificada**, não um defeito provado.
- **O `ibus` e o `fcitx5` nunca chegaram a compor**, nem para um cliente que não é o app. Não foi possível separar "o IME não funciona neste ambiente" de "o app o trata mal". O que se sabe do código: o app ignora `Ime::Preedit` (não desenha o texto em edição) e **nunca chama `set_ime_cursor_area`** (a janela de candidatos não tem onde ancorar). Isto é lacuna conhecida do código, **não corrigida** nesta rodada (a correção pede decisão de aparência, e sem IME funcionando aqui não haveria como verificá-la).
- **Teclas mortas e `Compose` foram mandadas por `xdotool`**, que injeta keysyms; um teclado ABNT2 físico, com a tecla `´` e o `ç`, não foi exercitado.
- O primeiro `Esc` depois de digitar na busca não a fechou numa rodada e fechou em duas outras idênticas; atribuí a atraso do app em software (não reproduzi).

## Desvios do roteiro

- O `ibus` pediu `IBUS_ADDRESS` lido do arquivo em `$XDG_CONFIG_HOME/ibus/bus/` e o endereço do D-Bus privado; sem isso a CLI dá "IBUS_IS_BUS assertion". Resolvido só no ambiente de rascunho.
- `setxkbmap -variant intl` não pegou na primeira tentativa; verifiquei com `setxkbmap -query` e usei keysyms mortos de qualquer forma.
- Locale `ja_JP.UTF-8` não está instalado (só `eucjp`), o que pode ter pesado no `fcitx5`/`mozc`; instalar locale exige aprovação, não fiz.

## O que ficou sem verificar

- **Wayland (`text-input-v3`):** tecla morta e `Compose` no KWin, no GNOME e no sway; IME por `text-input-v3` e `input-method-v2`. Nenhum foi feito nesta rodada.
- **IME de verdade:** preedit, candidatos e confirmação, com um motor que componha nesta máquina (precisa, no mínimo, de um locale e dos módulos do motor funcionando; o roteiro de quem for instalar é `ibus-anthy` ou `fcitx5-mozc` num X de verdade).
- **ABNT2 físico** e o comportamento do `AltGr`.
- **Campos das janelas de configurações e de editor de perfil** com tecla morta.
