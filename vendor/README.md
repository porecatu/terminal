# vendor/

Código de terceiros mantido no repositório, com patch nosso. Nada aqui é
membro do workspace (`exclude` no `Cargo.toml` da raiz); entra pelo
`[patch.crates-io]`.

## `winit/` — winit 0.30.13 com o patch de janela modal e o conserto do `flush`

Decisão em [ADR-0125](../docs/adr/0125-tela-de-configuracoes-como-dialogo-modal-no-linux.md).
Licença do crate: Apache-2.0 (`winit/LICENSE`), compatível com a GPLv3. Os
arquivos novos do patch levam `SPDX-License-Identifier: Apache-2.0`, a licença
do crate em que vivem, para o patch poder subir para o upstream como está.

O que o patch acrescenta, e nada mais:

- `winit::platform::modal::WindowExtModal::set_modal_parent(&self, parent)` —
  declara a janela diálogo modal de outra: `xdg_toplevel.set_parent` +
  `xdg_dialog_v1.set_modal` no Wayland, `WM_TRANSIENT_FOR` +
  `_NET_WM_STATE_MODAL` no X11.
- No Wayland, o global `xdg_wm_dialog_v1` (protocolo *staging* `xdg-dialog`, já
  gerado pelo `wayland-protocols` que o winit traz com a feature `staging`) é
  ligado em `WinitState::xdg_wm_dialog`; o `xdg_dialog_v1` de cada janela é
  criado no primeiro uso e destruído no `Drop` da janela.

E um conserto, fora do tema da janela modal: no Wayland, o `pump_events` do
`winit` tratava **qualquer** erro do `flush` da conexão como fatal, inclusive
`WouldBlock` (o socket cheio porque o compositor ainda não leu tudo), e o loop
saía com `ExitFailure(1)`. Sob saída intensa num compositor lento (inundar um
terminal com `seq`) o Porecatu morria sozinho. Agora `WouldBlock` é ignorado
(o `WaylandSource` do `calloop` já o trata assim) e só erro de verdade encerra
o loop. Achado na verificação do acesso remoto de 2026-12-03
([relatório](../docs/verificacao-linux-2026-12-03-acesso-remoto.md)). O
código é o do 0.30.13 publicado; não conferi se o upstream mais novo já
consertou, e vale propor o conserto lá.

O diff completo contra o crate publicado está em
`winit-0.30.13-porecatu.patch` (raiz do crate publicado = `a/`, este diretório
= `b/`).

### Ao subir o winit

1. Copiar o crate novo do registro para `vendor/winit` (sem `.cargo-ok`,
   `.cargo_vcs_info.json` e `Cargo.lock`).
2. Reaplicar o patch (`patch -p1 -d vendor/winit < vendor/winit-…-porecatu.patch`)
   e regerar o arquivo `.patch` com o nome da versão nova.
3. Se o upstream já tiver janela pai/modal no X11 e no Wayland, apagar o
   vendor e o `[patch.crates-io]`, e trocar `settings::set_modal_parent` pela
   API dele (ADR novo).
4. Conferir se o `flush` do `pump_events` (Wayland) ainda trata `WouldBlock`
   como fatal; se o upstream já consertou, o trecho do patch sai.
5. Verificar ao vivo num GNOME (headless serve, ver
   [descobertas](../docs/descobertas.md)): com a tela de configurações aberta,
   clicar na janela de terminal e dar `Alt+Tab` vindo de outro app deixam o
   foco de teclado na tela (ou no editor de perfil, se aberto).
