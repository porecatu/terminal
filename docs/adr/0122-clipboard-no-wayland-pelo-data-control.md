# ADR-0122 — Clipboard no Wayland pelo protocolo data-control do `arboard`

**Status:** Aceito — implementado; verificado ao vivo num sway 1.10.1 aninhado no X11, sem Xwayland; GNOME e KDE reais não verificados
**Data:** 2026-12-01
**Revê:** [ADR-0013](0013-mouse-selecao-e-clipboard.md) (**parcial**: só o risco "caminho Wayland do `arboard`")
**Relacionados:** [ADR-0115](0115-copiar-recortar-e-colar-nos-campos-de-texto.md)

## Contexto

O ADR-0013 escolheu o `arboard` para o clipboard e registrou como risco que o caminho Wayland dele pudesse não funcionar, com o `copypasta` como plano B e a verificação prometida para a F1. A verificação nunca aconteceu, por falta de ambiente Linux.

Na verificação de 2026-12-01, com o Porecatu rodando nativo num sway 1.10.1 aninhado no X11 e **sem Xwayland**, copiar e colar estavam mortos nos dois sentidos, no terminal e nos campos de texto. O log registrava `X11 server connection timed out because it was unreachable`. O `arboard` era compilado sem a feature `wayland-data-control`, e por isso só falava X11. Numa sessão Wayland real o clipboard dependia de existir um Xwayland, e o texto ia para a seleção X11 dele.

## Decisão

Ligar a feature `wayland-data-control` do `arboard` em `porecatu-ui`. Não troca o crate e não muda `clipboard.rs`.

- Com `WAYLAND_DISPLAY` presente e o compositor oferecendo o protocolo data-control (`wlr-data-control` ou `ext-data-control`: sway, KDE, Hyprland e outros), o `arboard` usa o clipboard Wayland nativo, pelo `wl-clipboard-rs`.
- Sem o protocolo, o `arboard` cai no X11, via Xwayland. É o comportamento de antes, então nenhum ambiente piora.
- No X11 puro nada muda (conferido ao vivo, e com o teste `copied_text_outlives_the_copy_call`).

Crates novos no grafo, todos com licença compatível com GPLv3: `wl-clipboard-rs` (MIT OR Apache-2.0), `tree_magic_mini` (MIT), `os_pipe` (MIT), `nom` (MIT), `petgraph` e `fixedbitset` (MIT OR Apache-2.0), `foldhash` (Zlib) e mais uma versão de `hashbrown` (MIT OR Apache-2.0).

## Consequências

- No Wayland, copiar e colar funcionam sem Xwayland, nos compositores com data-control.
- **O GNOME (Mutter) não oferece data-control**, e lá o clipboard continua dependendo do Xwayland, que o GNOME sobe sob demanda. Se isso falhar num GNOME real, o plano B do ADR-0013 (`copypasta`, que usa o `wl_display` do próprio `winit` e funciona em qualquer compositor) continua de pé.
- A seleção PRIMARY continua fora do v1 (ADR-0013, "Limitação conhecida").

## Alternativas descartadas

- **Trocar pelo `copypasta` agora.** Cobre também o GNOME, mas exige passar o display do `winit` para `clipboard.rs` e trocar a dependência. Fica como plano B para quando houver um GNOME real para verificar.
