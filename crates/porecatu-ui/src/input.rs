// SPDX-License-Identifier: GPL-3.0-or-later

//! Traduz eventos de teclado/mouse do `winit` para `porecatu_term`
//! (ADR-0008, ADR-0013) -- `porecatu-term` não conhece GUI, então a
//! tradução mora aqui, não lá.
//!
//! Cadeia de resolução do ADR-0008 para teclado: (1) modo de captura --
//! não existe em F1, sem rename/busca ainda; (2) keybind de aplicação --
//! hoje só rolagem do scrollback (`Shift+PageUp`/`PageDown`, ADR-0013) e
//! copiar/colar (`Ctrl+Shift+C`/`V`, ADR-0008), os únicos defaults que não
//! dependem de `porecatu-config` (F4); (3) terminal -- codifica em bytes e
//! escreve no PTY.
//!
//! Para mouse, a regra de conflito do ADR-0013 é a mesma em todo lugar:
//! `Shift` força o comportamento local (seleção ou rolagem) sempre; sem
//! `Shift`, o programa ganha se tiver pedido o mouse; senão, local.

use std::time::{Duration, Instant};

use porecatu_core::PaneId;
use porecatu_term::{
    Modifiers, MouseAction, MouseButton as TermMouseButton, SelectionKind, SelectionSide, TermKey,
    TermModes, TermScroll, Terminal, encode_ctrl_char, encode_key, encode_mouse_report,
    encode_text, wrap_paste,
};
use winit::event::{ElementState, KeyEvent, MouseButton as WinitMouseButton, MouseScrollDelta};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::clipboard;
use crate::paint::CellMetrics;

/// Janela de tempo entre cliques no mesmo lugar para contar como duplo/
/// triplo clique. Sem procedência de design (não é valor de aparência) --
/// é o mesmo tipo de constante de interação que o dobro-clique do próprio
/// SO usa; 500ms é a faixa comum (é também o default do Windows).
const MULTI_CLICK_THRESHOLD: Duration = Duration::from_millis(500);

/// Release decision shared by every button-like target (ADR-0081): the press
/// only arms, and the action runs when the button is released over the very
/// same target. Released elsewhere (or over nothing) cancels.
pub(crate) fn release_on_armed<T: PartialEq + Copy>(
    armed: Option<T>,
    released_over: Option<T>,
) -> Option<T> {
    armed.filter(|target| released_over == Some(*target))
}

pub fn modifiers_from(state: ModifiersState) -> Modifiers {
    Modifiers {
        shift: state.shift_key(),
        ctrl: state.control_key(),
        alt: state.alt_key(),
        super_: state.super_key(),
    }
}

fn named_term_key(named: NamedKey) -> Option<TermKey> {
    Some(match named {
        NamedKey::Enter => TermKey::Enter,
        NamedKey::Backspace => TermKey::Backspace,
        NamedKey::Tab => TermKey::Tab,
        NamedKey::Escape => TermKey::Escape,
        NamedKey::ArrowUp => TermKey::ArrowUp,
        NamedKey::ArrowDown => TermKey::ArrowDown,
        NamedKey::ArrowLeft => TermKey::ArrowLeft,
        NamedKey::ArrowRight => TermKey::ArrowRight,
        NamedKey::Home => TermKey::Home,
        NamedKey::End => TermKey::End,
        NamedKey::PageUp => TermKey::PageUp,
        NamedKey::PageDown => TermKey::PageDown,
        NamedKey::Insert => TermKey::Insert,
        NamedKey::Delete => TermKey::Delete,
        NamedKey::F1 => TermKey::Function(1),
        NamedKey::F2 => TermKey::Function(2),
        NamedKey::F3 => TermKey::Function(3),
        NamedKey::F4 => TermKey::Function(4),
        NamedKey::F5 => TermKey::Function(5),
        NamedKey::F6 => TermKey::Function(6),
        NamedKey::F7 => TermKey::Function(7),
        NamedKey::F8 => TermKey::Function(8),
        NamedKey::F9 => TermKey::Function(9),
        NamedKey::F10 => TermKey::Function(10),
        NamedKey::F11 => TermKey::Function(11),
        NamedKey::F12 => TermKey::Function(12),
        // Espaço, CapsLock, teclas de mídia etc.: sem codificação própria
        // de terminal -- cai para `event.text` (Espaço) ou é ignorada.
        _ => return None,
    })
}

/// Ponto de entrada do teclado. Eventos de IME (`Ime::Preedit`/`Commit`)
/// **não** passam por aqui -- vão direto pro terminal, sem consultar nada
/// (ADR-0008); ver `window_event` em `lib.rs`.
///
/// Devolve `true` quando a vista do scrollback rolou: só o motor muda, nenhum
/// byte chega do PTY e nenhum wakeup pede quadro, então quem chama pede o
/// redesenho. Sem isso a rolagem só aparecia no próximo evento que
/// redesenhasse (achado no Linux, X11).
#[must_use = "a scrolled view needs a redraw"]
pub fn handle_keyboard_input(
    terminal: &Terminal,
    modes: &TermModes,
    event: &KeyEvent,
    modifiers: Modifiers,
    scroll_on_input: bool,
) -> bool {
    if event.state != ElementState::Pressed {
        return false; // sem key-up reporting no v1
    }

    // `[terminal.scrollback] scroll_on_input` (RF-10.13): digitar volta ao
    // final, que é onde o prompt está. Só o passo 3 (bytes de verdade pro
    // programa) conta como "digitar" -- copiar/colar e a navegação do
    // scrollback (passo 2) não passam por aqui.
    let write = |bytes: Vec<u8>| {
        terminal.write(bytes);
        if scroll_on_input {
            terminal.scroll(TermScroll::Bottom);
        }
        scroll_on_input
    };

    // Passo 2: keybind de aplicação.
    if modifiers.ctrl && modifiers.shift && !modifiers.alt {
        match &event.logical_key {
            // Copiar/colar (ADR-0008 default Windows/Linux: Ctrl+Shift+C/V).
            Key::Character(s) if s.eq_ignore_ascii_case("c") => {
                clipboard_copy(terminal);
                return false;
            }
            Key::Character(s) if s.eq_ignore_ascii_case("v") => {
                clipboard_paste(terminal, modes);
                return false;
            }
            _ => {}
        }
    }
    if modifiers.shift && !modifiers.ctrl && !modifiers.alt {
        match &event.logical_key {
            // Rolagem do scrollback (ADR-0013). Tela alternativa -> ação
            // não faz nada, mas ainda não cai pro terminal (um binding que
            // casa nunca cai, ADR-0008).
            Key::Named(NamedKey::PageUp) => {
                if !modes.alt_screen {
                    terminal.scroll(TermScroll::PageUp);
                }
                return !modes.alt_screen;
            }
            Key::Named(NamedKey::PageDown) => {
                if !modes.alt_screen {
                    terminal.scroll(TermScroll::PageDown);
                }
                return !modes.alt_screen;
            }
            // RF-11.30: `scrollback.to_top`/`to_bottom` já tinham default
            // embutido e já entravam no mapa resolvido -- faltava só isto.
            Key::Named(NamedKey::Home) => {
                if !modes.alt_screen {
                    terminal.scroll(TermScroll::Top);
                }
                return !modes.alt_screen;
            }
            Key::Named(NamedKey::End) => {
                if !modes.alt_screen {
                    terminal.scroll(TermScroll::Bottom);
                }
                return !modes.alt_screen;
            }
            _ => {}
        }
    }

    // Passo 3: terminal.
    if let Key::Named(named) = &event.logical_key
        && let Some(term_key) = named_term_key(*named)
    {
        return write(encode_key(term_key, modifiers, modes));
    }

    let character = match &event.logical_key {
        Key::Character(s) => s.chars().next(),
        _ => None,
    };
    match encode_character_key(character, event.text.as_deref(), modifiers) {
        Some(bytes) => write(bytes),
        None => false,
    }
}

/// Bytes of a character key, shared by the local keyboard and the remote input
/// (ADR-0105 §7: one encoder only). `character` is the logical character of the
/// key, when it has one; `text` is what the key typed. Ctrl without Alt and a
/// character with a control byte gives that byte; otherwise the text goes
/// through `encode_text` (Alt prefixes ESC). `None` when there is nothing to
/// write.
pub(crate) fn encode_character_key(
    character: Option<char>,
    text: Option<&str>,
    modifiers: Modifiers,
) -> Option<Vec<u8>> {
    if modifiers.ctrl
        && !modifiers.alt
        && let Some(c) = character
        && let Some(byte) = encode_ctrl_char(c)
    {
        return Some(vec![byte]);
    }
    text.map(|text| encode_text(text, modifiers))
}

/// Copia a seleção corrente, se houver -- fatorado para ser chamado tanto
/// daqui (`Ctrl+Shift+C`) quanto do item "Copiar" do menu de contexto do
/// terminal (PRD-011 RF-11.14/RF-11.16, ADR-0041: tecla e menu não podem
/// divergir).
pub fn clipboard_copy(terminal: &Terminal) {
    if let Some(text) = terminal.selection_text() {
        clipboard::copy(&text);
    }
}

/// Cola do clipboard, envolvido em bracketed paste quando o modo está
/// ativo -- mesma fatoração de [`clipboard_copy`], para `Ctrl+Shift+V` e o
/// item "Colar" do menu de contexto do terminal usarem a mesma função.
pub fn clipboard_paste(terminal: &Terminal, modes: &TermModes) {
    if let Some(text) = clipboard::paste() {
        terminal.write(wrap_paste(&text, modes));
    }
}

/// Roda do mouse: reporta ao programa se ele pediu o mouse (e `Shift` não
/// estiver forçando local); senão rola o scrollback, ou -- na tela
/// alternativa, sem scrollback -- vira setas quando `alternate_scroll`
/// estiver ligado (RF-10.14); desligado, a roda não faz nada ali (não há
/// scrollback pra rolar, e a tradução pra setas é o que ele desliga).
///
/// Devolve `true` quando rolou o scrollback, pelo mesmo motivo de
/// [`handle_keyboard_input`]: quem chama pede o redesenho.
#[must_use = "a scrolled view needs a redraw"]
pub fn handle_mouse_wheel(
    terminal: &Terminal,
    modes: &TermModes,
    delta: MouseScrollDelta,
    modifiers: Modifiers,
    cell: CellPosition,
    scroll_multiplier: i32,
    alternate_scroll: bool,
) -> bool {
    let notches = match delta {
        MouseScrollDelta::LineDelta(_, y) => y,
        // Trackpad: sem notch discreto: 20px lógicos por linha é uma
        // aproximação de trabalho, sem procedência de design (não é valor
        // de aparência) -- ajustar se ficar ruim na prática.
        MouseScrollDelta::PixelDelta(pos) => (pos.y / 20.0) as f32,
    };
    if notches == 0.0 {
        return false;
    }
    let lines = (notches.signum() as i32) * scroll_multiplier;

    if !modifiers.shift && modes.mouse_reporting != porecatu_term::MouseReporting::None {
        let button = if lines > 0 {
            TermMouseButton::WheelUp
        } else {
            TermMouseButton::WheelDown
        };
        let mut bytes = Vec::new();
        for _ in 0..lines.abs() {
            if let Some(report) = encode_mouse_report(
                button,
                MouseAction::Press,
                cell.col,
                cell.row,
                modifiers,
                modes,
            ) {
                bytes.extend(report);
            }
        }
        if !bytes.is_empty() {
            terminal.write(bytes);
        }
        return false;
    }

    if modes.alt_screen {
        if !alternate_scroll {
            return false;
        }
        let key = if lines > 0 {
            TermKey::ArrowUp
        } else {
            TermKey::ArrowDown
        };
        let mut bytes = Vec::new();
        for _ in 0..lines.abs() {
            bytes.extend(encode_key(key, Modifiers::NONE, modes));
        }
        terminal.write(bytes);
        false
    } else {
        terminal.scroll(TermScroll::Lines(lines));
        true
    }
}

/// Posição do cursor do mouse em célula (linha/coluna, 0-based) e de que
/// lado dela -- o que decide se a borda da seleção inclui a célula.
#[derive(Debug, Clone, Copy)]
pub struct CellPosition {
    pub row: usize,
    pub col: usize,
    pub side: SelectionSide,
}

/// Posição lógica de um ponto em relação à origem do retângulo de
/// conteúdo, ambos em pixels lógicos -- mesma unidade de `CellMetrics`
/// (ADR-0018: só `WindowSurface` trabalha em físico). Satura em zero:
/// ponto à esquerda/acima do conteúdo mapeia na borda.
///
/// Existe pra evitar que a conversão físico->lógico seja reescrita (e
/// divirja) em cada chamador de `cell_at` -- já aconteceu de um mesmo bug
/// de unidade (misturar físico com lógico) se espalhar por cópia em cinco
/// pontos diferentes.
pub fn logical_point_in_content(point: (f32, f32), content_origin: (f32, f32)) -> (f64, f64) {
    (
        ((point.0 - content_origin.0) as f64).max(0.0),
        ((point.1 - content_origin.1) as f64).max(0.0),
    )
}

/// Converte posição em pixels lógicos (mesma unidade de `CellMetrics`,
/// tipicamente já produzida por `logical_point_in_content`) pra célula.
/// Fora da grade satura na borda -- arrastar a seleção até fora da janela
/// ainda estende até a última célula visível.
pub fn cell_at(x: f64, y: f64, metrics: CellMetrics, rows: usize, cols: usize) -> CellPosition {
    let col_f = (x as f32 / metrics.width).max(0.0);
    let row_f = (y as f32 / metrics.height).max(0.0);
    let col = (col_f as usize).min(cols.saturating_sub(1));
    let row = (row_f as usize).min(rows.saturating_sub(1));
    let side = if col_f.fract() < 0.5 {
        SelectionSide::Left
    } else {
        SelectionSide::Right
    };
    CellPosition { row, col, side }
}

fn term_button(button: WinitMouseButton) -> Option<TermMouseButton> {
    match button {
        WinitMouseButton::Left => Some(TermMouseButton::Left),
        WinitMouseButton::Middle => Some(TermMouseButton::Middle),
        WinitMouseButton::Right => Some(TermMouseButton::Right),
        _ => None,
    }
}

/// Conta cliques no mesmo lugar dentro de [`MULTI_CLICK_THRESHOLD`] para
/// decidir Simples/Semântica/Linha (RF-10.4). `winit` não dá isso pronto.
///
/// ADR-0053 §7 (riscos): o rastreador é **por janela**, não por painel --
/// com painéis divididos, dois cliques rápidos em painéis diferentes na
/// mesma célula (`(0, 0)` de cada grade, por exemplo) não podem contar como
/// duplo clique. `pane` guarda o painel do clique anterior junto da
/// posição; `register` exige os dois iguais para continuar a sequência.
#[derive(Debug, Default)]
pub struct ClickTracker {
    last: Option<(Instant, PaneId, usize, usize)>,
    count: u8,
}

impl ClickTracker {
    /// Registra um clique em `(row, col)` do painel `pane` e devolve a
    /// contagem atual (1 = simples, 2 = duplo, 3 = triplo, e cicla de volta
    /// pra 1).
    fn register(&mut self, pane: PaneId, row: usize, col: usize) -> u8 {
        let now = Instant::now();
        let continues = self.last.is_some_and(|(t, p, r, c)| {
            p == pane && r == row && c == col && now.duration_since(t) < MULTI_CLICK_THRESHOLD
        });
        self.count = if continues { (self.count % 3) + 1 } else { 1 };
        self.last = Some((now, pane, row, col));
        self.count
    }
}

fn selection_kind(click_count: u8, alt: bool) -> SelectionKind {
    // Alt+arraste é retangular independente da contagem de clique
    // (ADR-0013 lista os quatro gestos como alternativas, não combináveis).
    if alt {
        return SelectionKind::Block;
    }
    match click_count {
        1 => SelectionKind::Simple,
        2 => SelectionKind::Semantic,
        _ => SelectionKind::Lines,
    }
}

/// Clique/soltar do mouse na área do terminal.
#[allow(clippy::too_many_arguments)]
pub fn handle_mouse_button(
    terminal: &Terminal,
    modes: &TermModes,
    button: WinitMouseButton,
    pressed: bool,
    pane: PaneId,
    cell: CellPosition,
    modifiers: Modifiers,
    click_tracker: &mut ClickTracker,
    copy_on_select: bool,
) {
    let Some(term_button) = term_button(button) else {
        return;
    };

    // Shift força local sempre; sem Shift, o programa ganha se pediu o
    // mouse (ADR-0013 -- é a regra que deixa copiar de dentro do htop).
    if !modifiers.shift && modes.mouse_reporting != porecatu_term::MouseReporting::None {
        let action = if pressed {
            MouseAction::Press
        } else {
            MouseAction::Release
        };
        if let Some(bytes) =
            encode_mouse_report(term_button, action, cell.col, cell.row, modifiers, modes)
        {
            terminal.write(bytes);
        }
        return;
    }

    // Seleção local: só botão esquerdo. Botão do meio (colar PRIMARY) não
    // é suportado no v1 (RF-10.9); botão direito fica pro menu de
    // contexto, que é F2+.
    if term_button != TermMouseButton::Left {
        return;
    }

    if pressed {
        let count = click_tracker.register(pane, cell.row, cell.col);
        let kind = selection_kind(count, modifiers.alt);
        terminal.start_selection(kind, cell.row, cell.col, cell.side);
    } else if copy_on_select && let Some(text) = terminal.selection_text() {
        // RF-10.8: `copy_on_select` copia ao **soltar**, não durante o
        // arraste -- selecionar já é caro o bastante por frame sem também
        // escrever no clipboard a cada `CursorMoved`.
        clipboard::copy(&text);
    }
}

/// Movimento do mouse na área do terminal -- reporta ao programa (modo
/// 1002 com botão, 1003 mesmo sem) ou, localmente, estende a seleção em
/// andamento se o botão esquerdo estiver pressionado.
pub fn handle_mouse_motion(
    terminal: &Terminal,
    modes: &TermModes,
    cell: CellPosition,
    modifiers: Modifiers,
    button_down: Option<WinitMouseButton>,
) {
    if !modifiers.shift && modes.mouse_reporting != porecatu_term::MouseReporting::None {
        let button = button_down
            .and_then(term_button)
            .unwrap_or(TermMouseButton::None);
        if let Some(bytes) = encode_mouse_report(
            button,
            MouseAction::Motion,
            cell.col,
            cell.row,
            modifiers,
            modes,
        ) {
            terminal.write(bytes);
        }
        return;
    }

    if button_down == Some(WinitMouseButton::Left) {
        terminal.update_selection(cell.row, cell.col, cell.side);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0081: a button fires only when released over the very target the
    /// press armed; released elsewhere, over nothing, or never armed, it does
    /// not.
    #[test]
    fn release_fires_only_over_the_armed_target() {
        assert_eq!(release_on_armed(Some(3), Some(3)), Some(3));
        assert_eq!(release_on_armed(Some(3), Some(4)), None);
        assert_eq!(release_on_armed(Some(3), None), None);
        assert_eq!(release_on_armed(None, Some(3)), None);
        assert_eq!(release_on_armed::<u8>(None, None), None);
    }

    /// Regressão: um clique no "mesmo lugar lógico" tem que cair na mesma
    /// célula não importa o `scale_factor` da janela -- o bug original
    /// misturava um `cursor_position` físico com `CellMetrics` lógico (ou
    /// multiplicava um ponto já lógico por `scale` de novo antes de
    /// dividir), o que só era invisível em `scale == 1.0`.
    #[test]
    fn cell_at_is_stable_across_scale_factors() {
        let metrics = CellMetrics {
            width: 8.4,
            height: 17.0,
        };
        let content_origin = (10.0, 6.0);
        let logical_cursor = (94.0, 40.0);

        for &scale in &[1.0_f32, 1.25, 1.5, 2.0] {
            let physical_cursor = (
                logical_cursor.0 * scale as f64,
                logical_cursor.1 * scale as f64,
            );
            let logical_from_physical = (
                (physical_cursor.0 / scale as f64) as f32,
                (physical_cursor.1 / scale as f64) as f32,
            );
            let (content_x, content_y) =
                logical_point_in_content(logical_from_physical, content_origin);
            let cell = cell_at(content_x, content_y, metrics, 24, 80);

            assert_eq!(cell.col, 10, "scale {scale}: coluna divergiu");
            assert_eq!(cell.row, 2, "scale {scale}: linha divergiu");
        }
    }

    #[test]
    fn logical_point_in_content_saturates_at_zero() {
        let (x, y) = logical_point_in_content((5.0, 3.0), (10.0, 20.0));
        assert_eq!(x, 0.0);
        assert_eq!(y, 0.0);
    }
}
