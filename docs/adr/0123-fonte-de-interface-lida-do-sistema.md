# ADR-0123 — Fonte de interface lida do sistema

**Status:** Aceito — implementado; no Linux, verificado ao vivo num `gnome-shell --headless` 48 (Wayland) com o dconf do dono, e KDE, GTK genérico e o fator de escala do GNOME por sondagem com arquivos e `gsettings` simulados; Windows e macOS só compilados e testados nas funções puras, sem execução
**Data:** 2026-12-01
**Supersedes:** [ADR-0119](0119-tamanho-da-fonte-da-barra-de-abas-segue-o-sistema.md)
**Revê:** [ADR-0084](0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) (**parcial**: §6, a família do chrome no Linux)

## Contexto

O [ADR-0084](0084-fonte-do-sistema-e-ajustes-da-barra-de-abas.md) §6 fez o chrome usar a fonte de interface do sistema (`FontFace::System`): Segoe UI no Windows, Helvetica Neue no macOS e, no Linux, a `sans-serif` do fontconfig. O [ADR-0119](0119-tamanho-da-fonte-da-barra-de-abas-segue-o-sistema.md) deu ao rótulo da aba, ao nome do grupo e ao campo de renomear "o tamanho padrão da fonte do sistema", mas como **constante** por plataforma (12, 13 e 13,33 px), e registrou a leitura do sistema como dívida.

Nos testes de plataforma de 2026-12-01, no GNOME 48 (Wayland), com `org.gnome.desktop.interface font-name` = `'Iosevka Fixed 11'` (o padrão do Debian 13 é `'Cantarell 11'`), o chrome saía em DejaVu Sans a 13,33 px, enquanto o painel do GNOME e os apps GTK usavam a fonte e o tamanho escolhidos. O dono avaliou que o app não respeita a fonte de interface do sistema e pediu, primeiro, a família do GNOME e depois o **tamanho do sistema em qualquer sistema operacional e ambiente gráfico**, nunca fixo. Isso reverte a decisão do mesmo dia, anotada no roadmap, de manter a `sans-serif` do fontconfig no GNOME.

## Decisão

### Tamanho

Rótulo da aba, nome do grupo e campo de renomear (os campos de `TabBarStyle` que o ADR-0119 fixou) usam o tamanho da fonte de interface **lido do sistema**, em pixels lógicos (a escala do monitor continua com o render):

| Plataforma | Origem | Conversão |
|---|---|---|
| Windows | `MessageFont` (o `LOGFONTW` da fonte de mensagem do `NONCLIENTMETRICS`) em `HKCU\Control Panel\Desktop\WindowMetrics`, mais `AppliedDPI` ao lado e o "Tamanho do texto" da acessibilidade (`TextScaleFactor` em `HKCU\Software\Microsoft\Accessibility`) | `|lfHeight|` × 96 / `AppliedDPI` × `TextScaleFactor` / 100 |
| macOS | `NSFont.systemFontSize` | ponto = pixel lógico |
| Linux | a fonte do ambiente gráfico (abaixo) | 1 pt = 96/72 px; tamanho em `px` vale direto |

A fonte do ambiente gráfico, pelo `XDG_CURRENT_DESKTOP`:

| Ambiente | Onde |
|---|---|
| GNOME (e quem se declara GNOME: `ubuntu:GNOME`, `Budgie:GNOME`) | `gsettings get org.gnome.desktop.interface font-name`, vezes `text-scaling-factor` **só no Wayland** (no X11 o `gsd-xsettings` já o põe no `Xft.dpi`, de onde o `winit` tira o fator de escala da janela) |
| KDE | `[General] font` do primeiro `kdeglobals` de `XDG_CONFIG_HOME` e `XDG_CONFIG_DIRS` (formato do Qt: família, pontos, pixels) |
| XFCE | `xfconf-query -c xsettings -p /Gtk/FontName` |
| MATE | `gsettings get org.mate.interface font-name` |
| qualquer outro (i3, sway, Cinnamon...) | `gtk-font-name` do `settings.ini` do GTK 3 ou 4, do usuário para o sistema |

As descrições de GNOME, XFCE, MATE e GTK são do Pango (`"Família [estilos] [tamanho] [@variações]"`). Peso e estilo são ignorados: o chrome pede os pesos que pede.

Sem leitura (comando ausente, chave inexistente, valor inválido), vale o **fallback por plataforma**, os valores do ADR-0119: 12 px no Windows (Segoe UI 9 pt), 13 no macOS e 13,33 nas demais (10 pt, o padrão de GTK e Qt), `porecatu_render::SYSTEM_UI_FONT_FALLBACK_PX`. Os testes de `porecatu-ui` usam sempre o fallback (`tab_bar::system_ui_font_size`), para a geometria não depender da máquina.

A leitura acontece **uma vez por processo** (`OnceLock`), na primeira montagem do `TextMeasurer` ou do `TabBarStyle`: trocar a fonte no sistema vale ao reabrir o app. Nenhuma passa pelo D-Bus: `gsettings` e `xfconf-query` leem o banco direto (~5 ms medidos), e o registro e o AppKit são chamadas locais.

### Família, no Linux

A família da mesma fonte do ambiente vale para `FontFace::System` se está no `fontdb` (comparada sem diferenciar maiúsculas; o nome usado é o do `fontdb`). Senão, a `sans-serif` do fontconfig, como antes. Windows e macOS mantêm a família do ADR-0084.

### Escopo

Os demais textos do chrome (menus, diálogos, avisos, barra de status, tela de configurações, gerenciador de tarefas) continuam com os tamanhos das suas chaves `[appearance.*]`, como antes: este ADR troca só o que o ADR-0119 fixou.

### Código

`porecatu-render/src/system_font.rs`: `system_ui_font_size` e `SYSTEM_UI_FONT_FALLBACK_PX` (exportados), a leitura por plataforma e as funções puras testadas (`parse_pango`, `parse_qt_font`, `ini_value`, `gvariant_string`, `desktop_kind`, `windows_message_font_px`); `interface_family`, chamado por `TextMeasurer::build`. `porecatu-ui/src/tab_bar.rs`: `system_ui_font_size`, usado por `TabBarStyle::from_config`. Dependências novas no `porecatu-render`, já presentes na árvore nas mesmas versões: `winreg` `=0.10.1` (Windows, pelo `portable-pty`) e `objc2-app-kit` `=0.3.2` com `NSFont` (macOS, pelo `arboard`).

## Alternativas consideradas

- **`SystemParametersInfoW(SPI_GETNONCLIENTMETRICS)` no Windows.** É a API documentada, mas é `unsafe` (`unsafe_code = "deny"`, sem crate wrapper seguro que a exponha). O registro guarda a mesma estrutura e o `winreg` é seguro. O `TextScaleFactor` do registro não é documentado; a via suportada (`UISettings.TextScaleFactor`, WinRT) exigiria as features de WinRT do crate `windows`.
- **Portal `org.freedesktop.portal.Settings` pelo `zbus`** (já no grafo) no Linux. Seria uma fonte só para todos os ambientes, mas o portal só expõe as chaves do GNOME (`org.gnome.desktop.interface`), e é uma chamada D-Bus síncrona na main thread, no arranque, que pode demorar segundos se o portal for ativado sob demanda.
- **Ler o `gsettings` em todo Linux.** Fora do GNOME o valor existe (o dconf é do usuário), mas não é a fonte daquele ambiente: no i3 desta máquina ele valeria `Iosevka Fixed`, que ninguém escolheu para o i3.
- **Aplicar o tamanho a todo o chrome.** Mudaria o tamanho de menus, diálogos e configurações, hoje em chaves do TOML com aval visual, e tiraria essas chaves; fica para decisão própria do dono.

## Consequências

### Positivas

- O tamanho do texto da barra de abas acompanha a fonte de interface do sistema, inclusive as escalas de texto de acessibilidade do Windows e do GNOME.
- No Linux, a família do chrome é a do ambiente gráfico.

### Negativas

- Até dois processos curtos no arranque do Linux.
- Não acompanha a troca de fonte em tempo real.
- Com fonte grande, o rótulo corta antes (a aba tem altura e largura máxima fixas).
- Cinnamon, LXQt e outros ambientes com esquema próprio caem no `settings.ini` do GTK; o `forceFontDPI` do KDE não é aplicado.

### Riscos e mitigação

| Risco | Probabilidade | Impacto | Mitigação |
|---|---|---|---|
| `MessageFont` gravado numa resolução diferente da de `AppliedDPI`, ou `TextScaleFactor` já aplicado a ele, num Windows que ninguém verificou | Média | Médio: texto da barra em tamanho errado | verificação ao vivo no Windows, como dívida no roadmap; `windows_message_font_px` isola a fórmula |
| Comando ausente, esquema inexistente ou saída inesperada | Baixa | Baixo | toda falha cai no fallback da plataforma |
| Fonte de interface com métricas ruins para o chrome (monoespaçada larga, como neste caso) | Média | Baixo | é escolha do usuário, a mesma que o GTK respeita; o rótulo corta com reticências |
