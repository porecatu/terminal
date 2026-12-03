# Verificação do i3 (X11) no Linux — 2026-12-03 (item 4c)

Continuação de [verificacao-linux-2026-12-03.md](verificacao-linux-2026-12-03.md). Aqui está a regressão do que mudou depois da última verificação no i3 (tela de configurações modal, editor de perfil, arraste e destaque de aba, escalas), **com e sem `picom`**.

**Isto não é o i3 real do dono.** A sessão do dono é KDE Plasma em Wayland, então o i3 e o `picom` rodaram **dentro de um servidor X aninhado**. As diferenças que isso pode explicar estão em "O que o ambiente aninhado muda".

**Máquina:** a mesma das rodadas anteriores (Debian 13, i7-4700MQ, Haswell, 8 threads, Intel HD 4600). Desempenho é relativo a ela.

## Como foi montado

- **X aninhado:** `Xephyr :20 -screen 1280x800` aberto no Xwayland (`:1`) do **KWin virtual próprio** (o mesmo das rodadas anteriores). O X real do dono (`:0`) não foi tocado. `XDG_RUNTIME_DIR=/tmp/xdg-verif-i3` (700, apagado no fim), `HOME` e `XDG_*` de rascunho, `dbus-daemon` próprio **sem diretório de serviços**, `DISPLAY` só definido para `:20` depois de o Xephyr subir.
- **i3 4.24** com `-c` de rascunho (`font`, `default_border pixel 2`, `focus_follows_mouse no`; **sem regra de janela**, então o que flutua é a regra padrão do i3: diálogo e transiente flutuam). **`picom` 12.5** com `--backend xrender --config /dev/null -c` (o `glx` não existe no Xephyr); "ligado" e "desligado" são o mesmo X com o `picom` rodando ou parado (PID registrado, só ele).
- **Binário:** `--release`, sem instrumentação, do `HEAD` (`25e7e33`); `PORECATU_CONFIG`/`PORECATU_SESSION` de rascunho; `WINIT_X11_SCALE_FACTOR` por instância.
- **Entrada:** `xdotool` **global** (ponteiro, `mousedown`/`mouseup` com passos de 0,3 s e pausas de 1 s, e teclas por XTEST), nunca `--window` para clique.
- **Captura:** sem `picom`, `import -window root`; **com `picom`, `import -window root` lê preto** (as janelas redirecionadas não estão na raiz), então a captura vem do que o **KWin privado mostra** da janela do Xephyr (`spectacle`, recortado para o conteúdo X). Capturas e logs em `/tmp/claude-1000/s/647615924515/scratchpad/i3/shots/` e `.../out/` (não versionados); os nomes abaixo são relativos a essas pastas. A rodada **sem `picom`** dos itens 1 e 2 foi feita à mão, com os mesmos comandos do roteiro `run-12.sh`; dela ficaram as capturas (`02`, `04`, `05`, `06`), não o texto da saída. As rodadas com `picom` têm o texto em `out/12-*.txt`.

## Resultado

Tabela por item; "off" é sem `picom`, "on" é com `picom`.

| # | O que | off | on | Evidência |
|---|---|---|---|---|
| 1 | Tela de configurações como diálogo modal: `WM_TRANSIENT_FOR` = janela de terminal, `_NET_WM_STATE_MODAL`, tipo `_NET_WM_WINDOW_TYPE_DIALOG`, flutuante (regra padrão do i3), 900×640 | **Passou** | **Passou** | `out/12-picom.txt`, `out/12-picomplain.txt`, `shots/02-settings-nopicom.png` |
| 1 | Barra da janela de terminal só com o botão de **fechar** (`tiling_wm::is_tiling`) | **Passou** | **Passou** | `shots/01-first.png`, `shots/12-picomplain-1-settings.png` |
| 2 | Editor de perfil com a tela aberta: `WM_TRANSIENT_FOR` = a tela, modal, diálogo; **empilhamento** terminal < tela < editor (`_NET_CLIENT_LIST_STACKING`): o i3 **não** sobe a tela sobre o editor | **Passou** | **Passou** | `shots/04-editor-nopicom.png`, `out/12-picomplain.txt` |
| 2 | Com o editor aberto, a tela fica **sem região de entrada**: a janela sob o ponteiro (`xdotool getmouselocation`) em pontos da tela fora do editor é a **janela de terminal**, e dentro do editor é o editor | **Passou** | **Passou** | idem (`pointer window at (300,600) = 6291458`, a janela de terminal) |
| 2 | Clique sintético numa opção da tela ("General") com o editor aberto **não** muda a página: a tela continua em "Profiles" e o foco fica no editor | **Passou** | **Passou** | `shots/05-click-through.png`, `shots/12-picomplain-3-after-clickthrough.png` |
| 2 | Depois de fechar o editor, a tela **volta a receber entrada** (a janela sob o ponteiro é a tela e o clique em "General" muda a página) | **Passou** | **Passou** | `shots/06-after-editor-closed.png`, `shots/12-picomplain-4-after-editor-closed.png` |
| 2 | Botão de fechar do editor usa a **seta** | **Não verificado** | **Não verificado** | não achei como ler o cursor do X aninhado |
| 3 | Arrastar uma aba de uma janela para a barra de outra (escala 1,0): a aba muda de janela com o **processo vivo** e o scrollback junto | **Passou** | **Passou** | `shots/m-34-nopicom.png`, `shots/32-after-drag-picom.png`, `out/34-nopicom.txt` (o `echo MARK-$$` aparece na janela de destino; os PIDs dos shells seguem vivos) |
| 3 | A captura implícita do `winit` ainda entrega o `CursorMoved` fora da janela de origem | **Sim** | **Sim** | o arraste só funciona com esse evento; as duas rodadas acima |
| 4 | Soltar a aba **fora de toda janela** destaca numa janela nova (escala 1,0; as duas janelas foram postas flutuantes de 560×560 para sobrar tela vazia) | **Passou** | **Passou** | `shots/34-nopicom-5-after-detach.png`, `shots/34-after-detach-picom.png`: nasce uma terceira janela, com o `MARK`, processo vivo |
| 5 | Escala 1,33: barra de abas, texto e terminal nítidos e proporcionais; clique no "+" abre aba e no "x" fecha | **Passou** | **Passou** | `shots/41-s133-plus.png`, `shots/42-s133-closex.png`, `shots/5-picom133-*.png` |
| 5 | Escala 2,0: idem, e o **arraste entre janelas continua funcionando** | **Passou** | **Passou** | `shots/51-s200-plus.png`, `shots/54-s200-after-drag.png`, `shots/5-picom200-5-after-drag.png` (`MARK` na janela de destino, shells vivos) |
| 6 | Falhas | **Nenhuma do app** | **Nenhuma do app** | ver abaixo a falsa pista do `picom` |

**Nenhum defeito do app foi achado neste item; nenhum commit de correção.**

## Falsa pista do `picom` (não é do app)

Numa primeira rodada com o `picom` ligado, com opacidade inativa de 0,45 e sombras (`-i 0.45 --inactive-opacity-override -c -r 14 -o 0.6 …`, que usei para provar que a composição chegava à tela), **a tela de configurações apareceu como um retângulo preto atrás do editor**. Conferi antes de chamar de defeito:

- o pixmap da própria janela (`import -window <id da tela>`) tinha o conteúdo certo, escurecido: o app apresentou normalmente;
- mudei a **região de entrada** da tela por fora (`XShapeCombineRectangles`, `setshape.py` de rascunho) entre cheia e vazia com o `picom` rodando: o desenho **não** mudou;
- reiniciei o `picom` só com `-c` (sem opacidade inativa nem parâmetros de sombra) e a tela voltou a aparecer escurecida atrás do editor, em todas as repetições.

A causa **não** é a região de entrada vazia nem o app; foi a combinação de opções do `picom` no backend `xrender` do Xephyr. **Não isolei qual opção.** Os resultados da tabela são os da rodada com o `picom` simples. Prova de que o `picom` compunha de verdade: o log mostra `Screen redirected`, e com `-i 0.45` a janela de terminal inativa saiu translúcida (`shots/13-kwin-view-picom-inactive.png`).

## O que o ambiente aninhado muda

- **Sem GPU:** o Xephyr não expõe adaptador com aceleração; o app mostrou o aviso "No GPU acceleration… drawing in software" e desenhou em software. A rodada de 2026-12-01 no i3 real foi com GPU. Esta **não** verifica o caminho com GPU no X11.
- **`picom` só em `xrender`:** o backend `glx` (o que o dono usaria) não roda no Xephyr, e nada aqui diz como o `glx` trata a região de entrada vazia, a transparência ou o desfoque.
- **Xephyr não é um X real:** `RandR` e composição diferem; o tamanho da tela é fixo (1280×800), e foi preciso flutuar as janelas para ter área vazia onde soltar a aba no item 4.
- **O i3 aqui não tem a configuração do dono:** sem regras de janela, sem barra, sem espaços de trabalho extras.

## O que ficou sem verificar

- O **i3 real** do dono e o `picom` dele (GPU, `glx`, blur, transparência, regras de janela).
- **Destaque de aba em escala 2,0 e 1,33** (só em 1,0), e o arraste em 1,33.
- O **cursor** sobre o botão de fechar do editor (item 2).
- "Nitidez" foi **visual** (captura ampliada), sem métrica.
- Em escala 2,0 com duas janelas lado a lado, cada uma tem 320 px lógicos e a barra de abas fica mostrando só um pedaço da aba (setas de rolagem, sem rótulo visível): é o estreitamento esperado, não investiguei se o rótulo deveria caber.
- Item 3 com **grupo**, aba fixada, seleção, SSH, minimizada e DPI misto (já são dívida do roadmap).

## Desvios de processo

Os roteiros de rascunho foram escritos com `Write`; um ajuste do `run-12.sh` foi feito com `Edit`. Para o teste de A/B da região de entrada usei um script `python` de rascunho com `ctypes` (`setshape.py`). Nada disso entra no repositório.
