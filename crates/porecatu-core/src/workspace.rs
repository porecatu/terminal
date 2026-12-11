// SPDX-License-Identifier: GPL-3.0-or-later

//! `Workspace` (ADR-0006, revisto pelo ADR-0020): `Vec<Group>` de
//! `Vec<TabId>`, contador de IDs monotônico, aba ativa. Uma janela == um
//! `Workspace` (ADR-0015).
//!
//! Grupo implícito deixou de ser único (ADR-0020 §1): um `Workspace` tem
//! zero ou mais, um por *run* contíguo de abas sem grupo. Colapso passa a
//! afetar a ordem navegável, não só o desenho -- `navigable_order()` ao
//! lado de `visual_order()`. `new_tab` recebe o grupo de destino em vez de
//! escrever em `groups[0]`.
//!
//! Abas fixadas (ADR-0086 §1): `pinned` é uma lista ao lado de
//! `Vec<Group>`, fora de todo grupo. Toda `TabId` de `tabs` está em
//! exatamente um lugar -- `pinned` ou um `Group`. As operações de grupo
//! recusam fixada; atravessar a fronteira da zona é só `pin_tab`/`unpin_tab`.

use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::group::{Group, GroupColor};
use crate::id::{GroupId, TabId};
use crate::tab::Tab;

mod transfer;

pub use transfer::{DetachedGroup, DetachedTab, InsertAt};

/// Destino de [`Workspace::unpin_tab`] (ADR-0086 §1): onde a aba
/// desafixada entra na trilha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnpinTarget {
    /// Menu e ação (RF-21.10): um run implícito novo na frente de todos os
    /// grupos (funde com o primeiro grupo se ele já for implícito).
    TrackStart,
    /// Arraste para dentro de um grupo existente, na posição dada (mesma
    /// convenção de [`Workspace::move_tab_to_group_at`]).
    IntoGroup { group: GroupId, pos: usize },
    /// Arraste para fora de qualquer wrapper: run implícito novo no índice
    /// dado da lista de grupos (mesma convenção de
    /// [`Workspace::move_tab_to_new_run`]).
    NewRun { group_index: usize },
}

// `Eq` não dá para derivar: `Tab` carrega a árvore de painéis (ADR-0053
// §1), e o `ratio` do divisor é `f32`, que não é `Eq`. `PartialEq` continua
// -- é o que `assert_eq!` exige, e é usado nos testes deste módulo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// ADR-0086 §1: a zona de abas fixadas, na ordem da zona. Fora de todo
    /// grupo.
    #[serde(default)]
    pinned: Vec<TabId>,
    groups: Vec<Group>,
    /// Dados das abas, sem relação com a ordem visual -- a ordem visual
    /// vive só em `Group::tabs`.
    tabs: Vec<Tab>,
    active_tab: Option<TabId>,
    next_tab_id: u32,
    next_group_id: u32,
}

impl Workspace {
    /// Workspace novo não tem grupo nenhum -- "zero ou mais" (ADR-0020
    /// §1) inclui zero. O primeiro `new_tab` cria o primeiro run
    /// implícito.
    pub fn new() -> Self {
        Self {
            pinned: Vec::new(),
            groups: Vec::new(),
            tabs: Vec::new(),
            active_tab: None,
            next_tab_id: 0,
            next_group_id: 0,
        }
    }

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|g| g.id() == id)
    }

    fn group_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        self.groups.iter_mut().find(|g| g.id() == id)
    }

    fn group_index(&self, id: GroupId) -> Option<usize> {
        self.groups.iter().position(|g| g.id() == id)
    }

    pub fn group_of_tab(&self, id: TabId) -> Option<GroupId> {
        self.groups
            .iter()
            .find(|g| g.position_of(id).is_some())
            .map(Group::id)
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id() == id)
    }

    pub fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id() == id)
    }

    pub const fn active_tab(&self) -> Option<TabId> {
        self.active_tab
    }

    /// A zona de abas fixadas, na ordem da zona (ADR-0086 §1).
    pub fn pinned(&self) -> &[TabId] {
        &self.pinned
    }

    /// `true` se a aba está na zona de fixadas.
    pub fn is_pinned(&self, id: TabId) -> bool {
        self.pinned.contains(&id)
    }

    /// Ordem da **trilha**: grupos na ordem do `Vec`, abas na ordem dentro
    /// de cada grupo (ADR-0006: "a ordem visual é a ordem do modelo"). Não
    /// inclui as fixadas. É a definição antiga de `visual_order()` e é o
    /// que a sessão grava (ADR-0086 §1/§4).
    pub fn track_order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.groups.iter().flat_map(|g| g.tabs().iter().copied())
    }

    /// Ordem visual: as fixadas na ordem da zona, seguidas de
    /// [`Self::track_order`]. É o que a barra inteira desenha. **Revê o
    /// ADR-0020 §2** (ADR-0086 §1): ela deixou de ser o que a sessão grava
    /// -- a sessão usa `track_order()`, senão toda fixada abriria duas
    /// vezes.
    pub fn visual_order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.pinned.iter().copied().chain(self.track_order())
    }

    /// As fixadas, seguidas das abas de grupo não colapsado (RF-2.15,
    /// ADR-0020 §2, RF-21.4). Base de `tab.next`/`tab.prev`/`tab.goto_N`.
    /// A zona nunca colapsa. Continua sendo subsequência de
    /// `visual_order()` -- as duas partes são as mesmas, uma filtrada --,
    /// o que o teste de invariante confere.
    pub fn navigable_order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.pinned.iter().copied().chain(
            self.groups
                .iter()
                .filter(|g| !g.is_collapsed())
                .flat_map(|g| g.tabs().iter().copied()),
        )
    }

    fn fresh_group_id(&mut self) -> GroupId {
        next_group_id(&mut self.next_group_id)
    }

    /// RF-1.1: cria aba no grupo dado, na posição dada, com o `cwd` que o
    /// chamador já resolveu (aba ativa -> OSC 7 -> `startup_directory`,
    /// ADR-0017). A aba nova se torna a ativa.
    ///
    /// `group`: destino existente (implícito ou explícito), como a tabela
    /// do ADR-0006 prevê (`new_tab(group, pos)`) -- o grupo da aba ativa
    /// como default é responsabilidade de quem chama, não deste método
    /// (ADR-0020 §1). `None`, ou um `GroupId` que não existe mais, cria um
    /// run implícito novo no fim do `Vec<Group>` -- é o caminho de
    /// bootstrap do primeiro tab de um workspace vazio.
    pub fn new_tab(
        &mut self,
        group: Option<GroupId>,
        shell_name: impl Into<String>,
        cwd: Option<PathBuf>,
        pos: usize,
    ) -> TabId {
        self.new_tab_with(group, shell_name, cwd, pos, true)
    }

    /// [`Self::new_tab`] with the activation as a parameter (PRD-025,
    /// ADR-0107 section 2): the remote access creates a tab **without**
    /// taking the focus of whoever is at the desktop. `activate = false`
    /// leaves the active tab alone -- except in a workspace that had none,
    /// where the new tab becomes the active one (a workspace with tabs always
    /// has an active tab).
    pub fn new_tab_with(
        &mut self,
        group: Option<GroupId>,
        shell_name: impl Into<String>,
        cwd: Option<PathBuf>,
        pos: usize,
        activate: bool,
    ) -> TabId {
        let id = self.insert_tab(
            Tab::new(TabId::new(self.next_tab_id), shell_name),
            group,
            cwd,
            pos,
        );
        if activate || self.active_tab.is_none() {
            self.activate_tab(id);
        }
        id
    }

    /// ADR-0037 §1: cria a aba já em `NotStarted` -- reservado à
    /// restauração de sessão (F5 etapa 4), o único produtor desse estado.
    /// Ao contrário de [`Self::new_tab`], **não ativa** a aba: uma aba
    /// ainda sem shell não deveria se tornar a ativa como efeito colateral
    /// da própria criação -- quem restaura decide separadamente, no fim,
    /// qual aba de cada janela fica ativa (`Self::activate_tab`).
    pub fn new_tab_not_started(
        &mut self,
        group: Option<GroupId>,
        shell_name: impl Into<String>,
        cwd: Option<PathBuf>,
        pos: usize,
    ) -> TabId {
        self.insert_tab(
            Tab::new_not_started(TabId::new(self.next_tab_id), shell_name),
            group,
            cwd,
            pos,
        )
    }

    /// ADR-0053 §11: cria a aba a partir de uma árvore de painéis já
    /// construída (restauração de sessão com layout, `Tab::from_panes`) --
    /// cada folha já traz o `cwd` dela, então, ao contrário de
    /// [`Self::insert_tab`], nada é sobrescrito por cima. Não ativa, pelo
    /// mesmo motivo de [`Self::new_tab_not_started`]: quem restaura decide
    /// separadamente, no fim, qual aba de cada janela fica ativa.
    pub fn insert_tab_with_panes(
        &mut self,
        group: Option<GroupId>,
        panes: crate::pane::PaneTree,
        pos: usize,
    ) -> TabId {
        let id = TabId::new(self.next_tab_id);
        self.next_tab_id += 1;
        self.tabs.push(Tab::from_panes(id, panes));

        let group_index = match group.and_then(|g| self.group_index(g)) {
            Some(index) => index,
            None => {
                let fresh = Group::new_implicit(self.fresh_group_id());
                self.groups.push(fresh);
                self.groups.len() - 1
            }
        };
        self.groups[group_index].insert(pos, id);
        id
    }

    /// ADR-0086 §1/§5: o par de [`Self::insert_tab_with_panes`] para a
    /// abertura das fixadas -- a aba nasce direto na zona, em
    /// `pinned[pos]` (saturando no fim), fora de todo grupo. Não ativa
    /// nada (RF-21.14).
    pub fn insert_pinned_tab_with_panes(
        &mut self,
        panes: crate::pane::PaneTree,
        pos: usize,
    ) -> TabId {
        let id = TabId::new(self.next_tab_id);
        self.next_tab_id += 1;
        self.tabs.push(Tab::from_panes(id, panes));
        let pos = pos.min(self.pinned.len());
        self.pinned.insert(pos, id);
        id
    }

    /// Núcleo comum de [`Self::new_tab`]/[`Self::new_tab_not_started`]:
    /// gera o `cwd`, insere no `Vec<Tab>` e posiciona no grupo (existente,
    /// ou um run implícito novo no fim se `group` for `None`/inexistente).
    /// Não ativa -- ativar é decisão de cada chamador.
    fn insert_tab(
        &mut self,
        mut tab: Tab,
        group: Option<GroupId>,
        cwd: Option<PathBuf>,
        pos: usize,
    ) -> TabId {
        self.next_tab_id += 1;
        let id = tab.id();
        if let Some(cwd) = cwd {
            tab.set_cwd(cwd);
        }
        self.tabs.push(tab);

        let group_index = match group.and_then(|g| self.group_index(g)) {
            Some(index) => index,
            None => {
                let fresh = Group::new_implicit(self.fresh_group_id());
                self.groups.push(fresh);
                self.groups.len() - 1
            }
        };
        self.groups[group_index].insert(pos, id);
        id
    }

    /// Conveniência de `tab.new`: sempre no fim do grupo da aba ativa, ou
    /// num run implícito novo se não houver aba ativa (workspace vazio).
    /// É o caminho que `porecatu-ui` (RF-1.1) usa.
    ///
    /// Com a aba ativa **fixada** (sem grupo), a aba nova vai para o fim
    /// da trilha, como [`Self::append_ungrouped_tab`] (ADR-0087 §6): no
    /// último run implícito se a trilha terminar em um, num run novo caso
    /// contrário -- nunca para dentro da zona.
    pub fn append_tab(&mut self, shell_name: impl Into<String>, cwd: Option<PathBuf>) -> TabId {
        self.append_tab_with(shell_name, cwd, true)
    }

    /// [`Self::append_tab`] with the activation as a parameter (see
    /// [`Self::new_tab_with`]): the same place, active or not.
    pub fn append_tab_with(
        &mut self,
        shell_name: impl Into<String>,
        cwd: Option<PathBuf>,
        activate: bool,
    ) -> TabId {
        if self.active_tab.is_some_and(|id| self.is_pinned(id)) {
            return self.append_ungrouped_tab_with(shell_name, cwd, activate);
        }
        let group = self.active_tab().and_then(|id| self.group_of_tab(id));
        let pos = group
            .and_then(|g| self.group(g))
            .map_or(0, |g| g.tabs().len());
        self.new_tab_with(group, shell_name, cwd, pos, activate)
    }

    /// Cria uma aba **sem grupo**, no fim da barra: no último run
    /// implícito se a barra já terminar em um, num run implícito novo
    /// caso contrário. Ao contrário de [`Self::append_tab`], ignora o
    /// grupo da aba ativa.
    ///
    /// É o caminho do "+" que fecha a trilha, que existe justamente para
    /// o caso em que **toda** aba está em grupo explícito -- aí não há
    /// run de abas soltas cujo "+" pudesse criar aqui. Quando há um, o
    /// botão do fim da trilha não aparece e é o do run que chama isto.
    pub fn append_ungrouped_tab(
        &mut self,
        shell_name: impl Into<String>,
        cwd: Option<PathBuf>,
    ) -> TabId {
        self.append_ungrouped_tab_with(shell_name, cwd, true)
    }

    /// [`Self::append_ungrouped_tab`] with the activation as a parameter
    /// (see [`Self::new_tab_with`]).
    pub fn append_ungrouped_tab_with(
        &mut self,
        shell_name: impl Into<String>,
        cwd: Option<PathBuf>,
        activate: bool,
    ) -> TabId {
        let trailing_implicit = self
            .groups
            .last()
            .filter(|g| !g.is_explicit())
            .map(|g| (g.id(), g.tabs().len()));
        let (group, pos) = match trailing_implicit {
            Some((id, len)) => (Some(id), len),
            None => (None, 0),
        };
        self.new_tab_with(group, shell_name, cwd, pos, activate)
    }

    /// Escada de foco do RF-1.5/RF-2.14 (ADR-0020 §3), numa função só,
    /// usada por `close_tab` e `collapse_group`. `group_index` é o grupo
    /// de origem (ainda presente em `self.groups`, possivelmente vazio);
    /// `next_sibling`/`prev_sibling` são a vizinha dentro dele, já
    /// resolvida pelo chamador -- os dois primeiros níveis da escada.
    /// Grupo colapsado é pulado, nunca expandido.
    fn focus_ladder(
        &self,
        group_index: usize,
        next_sibling: Option<TabId>,
        prev_sibling: Option<TabId>,
    ) -> Option<TabId> {
        if let Some(t) = next_sibling {
            return Some(t);
        }
        if let Some(t) = prev_sibling {
            return Some(t);
        }
        for g in self.groups.iter().skip(group_index + 1) {
            if !g.is_collapsed()
                && let Some(&first) = g.tabs().first()
            {
                return Some(first);
            }
        }
        for g in self.groups[..group_index.min(self.groups.len())]
            .iter()
            .rev()
        {
            if !g.is_collapsed()
                && let Some(&last) = g.tabs().last()
            {
                return Some(last);
            }
        }
        None
    }

    /// Último recurso de `close_tab`, quando [`Self::focus_ladder`] não
    /// achou aba visível: a aba de um grupo colapsado, procurando na mesma
    /// direção da escada (depois de `group_index`, depois antes dele). Do
    /// grupo, a última aba visitada (ADR-0020 §6), senão a primeira.
    fn collapsed_fallback(&self, group_index: usize) -> Option<TabId> {
        let split = (group_index + 1).min(self.groups.len());
        let (before, after) = self.groups.split_at(split);
        after
            .iter()
            .chain(before.iter().rev())
            .filter(|g| g.is_collapsed())
            .find_map(collapsed_group_target)
    }

    /// A aba que a escada da trilha daria **a partir do início**
    /// (ADR-0086 §1): a primeira aba de grupo não colapsado; se só houver
    /// grupo colapsado, o equivalente de [`Self::collapsed_fallback`]
    /// (ativá-la o expande, RF-2.17). Destino de fechar a última fixada.
    fn track_start_target(&self) -> Option<TabId> {
        self.groups
            .iter()
            .filter(|g| !g.is_collapsed())
            .find_map(|g| g.tabs().first().copied())
            .or_else(|| {
                self.groups
                    .iter()
                    .filter(|g| g.is_collapsed())
                    .find_map(collapsed_group_target)
            })
    }

    /// RF-1.2/RF-1.5: remove a aba. Devolve a aba ativa do workspace
    /// depois da remoção (`None` se ele ficou sem nenhuma aba alcançável).
    /// Não bloqueia em I/O nem em confirmação: quem decide se a aba pode
    /// fechar (RF-1.6, ADR-0017) e quem drena o PTY é o `ui`, antes de
    /// chamar isto. Se o grupo de origem ficar vazio, ele é removido
    /// (RF-2.7); se isso deixar dois runs implícitos lado a lado, eles se
    /// fundem (ADR-0020 §1).
    ///
    /// ADR-0086 §1, foco depois de fechar: uma **fixada** ativa passa o
    /// foco para a fixada seguinte, senão a anterior, senão a primeira aba
    /// alcançável da trilha. Uma aba da trilha segue a escada de sempre e,
    /// se ela não achar nada, cai na **última** fixada -- o que impede
    /// `None` com fixadas vivas (RF-21.25).
    pub fn close_tab(&mut self, id: TabId) -> Option<TabId> {
        self.remove_tab(id)?;
        self.active_tab
    }

    /// Common core of [`Self::close_tab`] and the `take_*` operations of
    /// `transfer` (ADR-0090 §1): removes the tab from the workspace with
    /// every rule of `close_tab` (RF-2.7, `normalize_groups`, the focus
    /// ladder of ADR-0020 §3 revised by ADR-0086 §1) and hands the `Tab`
    /// back instead of dropping it. `None` when the tab is unknown, with
    /// nothing changed.
    fn remove_tab(&mut self, id: TabId) -> Option<Tab> {
        let tab_index = self.tabs.iter().position(|t| t.id() == id)?;
        if let Some(pin_pos) = self.pinned.iter().position(|&t| t == id) {
            self.pinned.remove(pin_pos);
            let tab = self.tabs.remove(tab_index);
            if self.active_tab == Some(id) {
                let next = self
                    .pinned
                    .get(pin_pos)
                    .or_else(|| {
                        pin_pos
                            .checked_sub(1)
                            .and_then(|previous| self.pinned.get(previous))
                    })
                    .copied()
                    .or_else(|| self.track_start_target());
                match next {
                    Some(next) => {
                        self.activate_tab(next);
                    }
                    None => self.active_tab = None,
                }
            }
            return Some(tab);
        }
        let (tab, group_index, removed_pos) = self.strip_track_tab(id)?;

        if self.active_tab == Some(id) {
            let group = &self.groups[group_index];
            let next_sibling = group.tabs().get(removed_pos).copied();
            let prev_sibling = if next_sibling.is_none() {
                removed_pos
                    .checked_sub(1)
                    .and_then(|p| group.tabs().get(p))
                    .copied()
            } else {
                None
            };
            // A escada pula grupo colapsado; se só sobrou aba em grupo
            // colapsado, ela ainda existe e a janela não está vazia --
            // ativá-la expande o grupo (RF-2.17). Sem isso, `None` aqui
            // fazia a UI fechar a janela com abas vivas dentro dele.
            let next = self
                .focus_ladder(group_index, next_sibling, prev_sibling)
                .or_else(|| self.collapsed_fallback(group_index))
                .or_else(|| self.pinned.last().copied());
            match next {
                Some(next) => {
                    self.activate_tab(next);
                }
                None => self.active_tab = None,
            }
        }

        self.normalize_groups();
        Some(tab)
    }

    /// Takes a **track** tab out of its group and out of `tabs`, touching
    /// nothing else: no focus change, no `normalize_groups` (the group may
    /// be left empty). Returns the tab, the index of the group it was in
    /// and its position there. `None` -- nothing changed -- for an unknown
    /// or pinned tab. Shared by [`Self::remove_tab`] and `move_tabs`
    /// (ADR-0091 §6), which must not move focus.
    fn strip_track_tab(&mut self, id: TabId) -> Option<(Tab, usize, usize)> {
        let tab_index = self.tabs.iter().position(|t| t.id() == id)?;
        let group_index = self
            .groups
            .iter()
            .position(|g| g.position_of(id).is_some())?;
        let removed_pos = self.groups[group_index]
            .remove(id)
            .expect("posição verificada acima");
        let tab = self.tabs.remove(tab_index);
        Some((tab, group_index, removed_pos))
    }

    /// RF-1.15 (arraste) e RF-1.17 (teclado): reordena dentro do próprio
    /// grupo. Mover entre grupos é o arraste/`tab.move_to_group` da etapa
    /// 6 -- fora do escopo deste método de propósito. Uma aba **fixada**
    /// não está em grupo: devolve `false` (a zona reordena com
    /// [`Self::move_pinned`], ADR-0086 §1).
    pub fn move_tab(&mut self, id: TabId, pos: usize) -> bool {
        let Some(group) = self.groups.iter_mut().find(|g| g.position_of(id).is_some()) else {
            return false;
        };
        group.move_within(id, pos)
    }

    /// RF-1.13 (clique ativa) e base de `next_tab`/`prev_tab`/goto-índice.
    /// RF-1.22: visitar a aba limpa seus indicadores de atividade e
    /// campainha. Atualiza o MRU (`last_active`) do grupo da aba
    /// (ADR-0020 §6).
    ///
    /// **RF-2.17: se o grupo da aba estiver colapsado, ele expande.** A aba
    /// ativa não pode ficar fora da trilha -- é o único estado em que a
    /// barra não mostraria onde o usuário está. As duas fontes que o
    /// requisito cita (busca, F6; restauração de sessão, F5) não existem
    /// ainda, e nenhum caminho da F3 ativa aba oculta: `next_tab`/`prev_tab`
    /// e o goto-índice andam sobre [`Self::navigable_order`], e
    /// `next_group`/`prev_group` pulam grupo colapsado. A regra entra no
    /// modelo agora para que o primeiro desses caminhos a aparecer não
    /// tenha de descobri-la de novo.
    ///
    /// Não há laço com [`Self::collapse_group`]: a escada de foco dele
    /// nunca devolve aba do grupo que está colapsando (ela pula grupo
    /// colapsado e começa **depois** do índice dele).
    pub fn activate_tab(&mut self, id: TabId) -> bool {
        if self.tab(id).is_none() {
            return false;
        }
        self.active_tab = Some(id);
        self.tab_mut(id).expect("checado acima").clear_indicators();
        if let Some(group) = self.groups.iter_mut().find(|g| g.position_of(id).is_some()) {
            group.set_last_active(id);
            if group.is_collapsed() {
                group.set_collapsed(false);
            }
        }
        true
    }

    /// RF-1.11, revisto por RF-2.15: próxima aba na ordem **navegável**,
    /// circulando -- abas de grupo colapsado não participam.
    pub fn next_tab(&mut self) -> Option<TabId> {
        self.step_tab(1)
    }

    /// RF-1.11, revisto por RF-2.15: aba anterior na ordem navegável,
    /// circulando.
    pub fn prev_tab(&mut self) -> Option<TabId> {
        self.step_tab(-1)
    }

    fn step_tab(&mut self, delta: isize) -> Option<TabId> {
        let order: Vec<TabId> = self.navigable_order().collect();
        if order.is_empty() {
            return None;
        }
        let current = self.active_tab?;
        let idx = order.iter().position(|&t| t == current)?;
        let len = order.len() as isize;
        let next_idx = (idx as isize + delta).rem_euclid(len) as usize;
        let next = order[next_idx];
        self.activate_tab(next);
        Some(next)
    }

    /// RF-2.21: próximo grupo, ativando **a última aba visitada dele**
    /// (ADR-0020 §6). Devolve a aba ativada.
    pub fn next_group(&mut self) -> Option<TabId> {
        self.step_group(1)
    }

    /// RF-2.21: grupo anterior, ativando a última aba visitada dele.
    pub fn prev_group(&mut self) -> Option<TabId> {
        self.step_group(-1)
    }

    /// Anda de grupo em grupo na ordem visual (a ordem do `Vec`),
    /// circulando. Três regras, todas do ADR-0020 §6:
    ///
    /// - **Grupo colapsado é pulado.** Entrar nele exigiria expandi-lo, e
    ///   `group.next` é navegação, não uma operação que muda a barra.
    /// - Grupo **vazio** também é pulado: não há aba para ativar. Um run
    ///   implícito vazio não sobrevive a `normalize_groups`, mas um
    ///   `GroupId` explícito recém-criado pode passar por aqui antes de
    ///   receber abas.
    /// - O destino é `last_active` do grupo; se ele for `None` -- grupo
    ///   nunca visitado, ou a aba registrada foi fechada -- vale a
    ///   **primeira** aba dele.
    ///
    /// Sem grupo de origem navegável (nenhuma aba ativa, ou a ativa está
    /// num grupo que acabou de colapsar) o gesto entra pela ponta: o
    /// primeiro candidato indo para frente, o último indo para trás.
    fn step_group(&mut self, delta: isize) -> Option<TabId> {
        let candidates: Vec<usize> = self
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.is_collapsed() && !g.tabs().is_empty())
            .map(|(index, _)| index)
            .collect();
        if candidates.is_empty() {
            return None;
        }

        let current = self
            .active_tab
            .and_then(|tab| self.group_of_tab(tab))
            .and_then(|group| self.group_index(group))
            .and_then(|index| candidates.iter().position(|&c| c == index));

        let len = candidates.len() as isize;
        let target = match current {
            Some(pos) => candidates[(pos as isize + delta).rem_euclid(len) as usize],
            None if delta >= 0 => candidates[0],
            None => candidates[candidates.len() - 1],
        };

        let group = &self.groups[target];
        let tab = group
            .last_active()
            .filter(|id| group.position_of(*id).is_some())
            .or_else(|| group.tabs().first().copied())?;
        self.activate_tab(tab);
        Some(tab)
    }

    /// RF-1.12: acesso direto por índice na ordem **navegável** da janela
    /// inteira (0-based; `tab.goto_1` do catálogo de ações é índice 0).
    /// Colapsar um grupo renumera -- deliberado, ADR-0020 §2.
    pub fn tab_at_navigable_index(&self, index: usize) -> Option<TabId> {
        self.navigable_order().nth(index)
    }

    /// `tab.goto_N`: resolve pelo índice navegável e ativa.
    pub fn activate_navigable_index(&mut self, index: usize) -> Option<TabId> {
        let id = self.tab_at_navigable_index(index)?;
        self.activate_tab(id);
        Some(id)
    }

    /// RF-2.13/RF-2.14: colapsa ou expande. `false` sobre grupo implícito
    /// ou `id` inexistente (ADR-0006: implícito não colapsa). Colapsar um
    /// grupo com a aba ativa move o foco pela mesma escada do RF-1.5, a
    /// partir do nível 3 (ADR-0020 §3) -- a vizinha dentro do próprio
    /// grupo não entra, porque o grupo inteiro está saindo de vista, nunca
    /// expandido de volta automaticamente.
    pub fn collapse_group(&mut self, id: GroupId, collapsed: bool) -> bool {
        let Some(group_index) = self.group_index(id) else {
            return false;
        };
        if !self.groups[group_index].set_collapsed(collapsed) {
            return false;
        }
        if collapsed
            && let Some(active) = self.active_tab
            && self.groups[group_index].position_of(active).is_some()
        {
            // Sem aba alcançável na trilha, o foco cai na última fixada
            // (ADR-0086 §1) -- a zona nunca colapsa.
            match self
                .focus_ladder(group_index, None, None)
                .or_else(|| self.pinned.last().copied())
            {
                Some(next) => {
                    self.activate_tab(next);
                }
                None => self.active_tab = None,
            }
        }
        // Expandir seleciona a primeira aba do grupo.
        if !collapsed && let Some(first) = self.groups[group_index].tabs().first().copied() {
            self.activate_tab(first);
        }
        true
    }

    /// Expands `id` without visiting it: unlike [`Self::collapse_group`] with
    /// `collapsed == false`, it does not activate the first tab of the group,
    /// so the active tab, the indicators (activity, bell) of every tab and the
    /// group's `last_active` stay as they were (ADR-0111 section 1: a remote
    /// expansion is not a visit). The resulting tab order is the same as the
    /// local expansion's. `false` on an implicit group or an unknown `id`;
    /// expanding a group that is already expanded is `true` and changes
    /// nothing.
    pub fn expand_group_in_place(&mut self, id: GroupId) -> bool {
        self.group_mut(id).is_some_and(|g| g.set_collapsed(false))
    }

    /// RF-2.9. `false` sobre grupo implícito ou `id` inexistente.
    pub fn rename_group(&mut self, id: GroupId, name: impl Into<String>) -> bool {
        self.group_mut(id).is_some_and(|g| g.rename(name))
    }

    /// RF-2.10. `false` sobre grupo implícito ou `id` inexistente.
    pub fn set_group_color(&mut self, id: GroupId, color: GroupColor) -> bool {
        self.group_mut(id).is_some_and(|g| g.set_color(color))
    }

    /// ADR-0020 §5: conta o uso de cada cor entre os grupos existentes
    /// (cor escolhida à mão conta também) e devolve a menos usada; empate
    /// vai para o menor índice da paleta. Com seis grupos ou menos isso é
    /// sempre "a próxima cor ainda não usada" (RF-2.4); a regra de empate
    /// só se manifesta a partir do sétimo.
    pub fn next_auto_color(&self) -> GroupColor {
        let mut counts = [0u32; GroupColor::ALL.len()];
        for g in &self.groups {
            if let Some(color) = g.color() {
                counts[color.index()] += 1;
            }
        }
        let (index, _) = counts
            .iter()
            .enumerate()
            .min_by_key(|&(_, count)| *count)
            .expect("paleta não vazia");
        GroupColor::ALL[index]
    }

    /// RF-2.4/RF-2.5: cria grupo explícito com as abas dadas. A ordem
    /// interna do grupo novo é a ordem em que as abas aparecem **na
    /// barra**, não a ordem de seleção (correção de fato do ADR-0006,
    /// decidida no ADR-0020). `ids` vazio devolve `None` -- seleção vazia
    /// operar sobre a aba ativa é resolvido por quem chama (ADR-0021), não
    /// aqui.
    ///
    /// Um run **implícito** que perde abas para o grupo novo se divide de
    /// verdade em até dois -- o pedaço antes e o pedaço depois (ADR-0020
    /// §1) -- o que é o que permite ao grupo novo nascer no meio da barra,
    /// com abas soltas dos dois lados. Um grupo **explícito** de origem
    /// nunca se divide: ele só perde membro(s) e continua um objeto só
    /// (RF-2.7 remove se ficar vazio). Nenhum documento cobre selecionar
    /// abas que já pertencem a um grupo explícito diferente; esta é uma
    /// escolha de implementação, não uma decisão de produto.
    pub fn group_tabs(
        &mut self,
        ids: &[TabId],
        name: impl Into<String>,
        color: GroupColor,
    ) -> Option<GroupId> {
        if ids.is_empty() {
            return None;
        }
        let mut selected: HashSet<TabId> = ids.iter().copied().collect();
        if !selected.iter().all(|id| self.tab(*id).is_some()) {
            return None;
        }
        // ADR-0086 §1: fixada não entra em grupo -- sai da seleção, e se
        // nada sobrar o comportamento é o de seleção vazia.
        selected.retain(|id| !self.is_pinned(*id));
        if selected.is_empty() {
            return None;
        }

        let new_group_id = self.fresh_group_id();
        let new_group_tabs: Vec<TabId> = self
            .track_order()
            .filter(|t| selected.contains(t))
            .collect();
        let mut new_group_slot = {
            let mut g = Group::new_explicit(new_group_id, name, color);
            for t in &new_group_tabs {
                let p = g.tabs().len();
                g.insert(p, *t);
            }
            Some(g)
        };

        let old_groups = std::mem::take(&mut self.groups);
        let mut rebuilt: Vec<Group> = Vec::with_capacity(old_groups.len() + 1);

        for group in old_groups {
            if group.is_implicit() {
                let mut run: Vec<TabId> = Vec::new();
                for t in group.into_tabs() {
                    if selected.contains(&t) {
                        if !run.is_empty() {
                            let id = next_group_id(&mut self.next_group_id);
                            rebuilt.push(implicit_group_from(id, std::mem::take(&mut run)));
                        }
                        if let Some(g) = new_group_slot.take() {
                            rebuilt.push(g);
                        }
                    } else {
                        run.push(t);
                    }
                }
                if !run.is_empty() {
                    let id = next_group_id(&mut self.next_group_id);
                    rebuilt.push(implicit_group_from(id, run));
                }
            } else {
                // Grupo explícito não se divide (comentário do método) --
                // mas o grupo novo ainda precisa entrar do lado certo do
                // que sobrou, senão a ordem visual inverte: se a primeira
                // aba do grupo original é uma das selecionadas, a extração
                // "começou pela frente" e o grupo novo vai antes do que
                // sobrou; senão, vai depois. Bug real (F3 etapa 6):
                // empurrar sempre antes invertia a ordem sempre que a
                // aba extraída não era a primeira.
                let before = group.tabs().len();
                let starts_with_selected =
                    group.tabs().first().is_some_and(|t| selected.contains(t));
                let mut group = group;
                group.retain_tabs(|t| !selected.contains(&t));
                let shrunk = before != group.tabs().len();
                if shrunk
                    && starts_with_selected
                    && let Some(g) = new_group_slot.take()
                {
                    rebuilt.push(g);
                }
                if !group.is_empty() {
                    rebuilt.push(group);
                }
                if shrunk
                    && !starts_with_selected
                    && let Some(g) = new_group_slot.take()
                {
                    rebuilt.push(g);
                }
            }
        }
        // As abas selecionadas sempre existem em algum grupo (validado no
        // início), então a varredura sempre encontra pelo menos uma --
        // `new_group_slot` já foi consumido nesse ponto. Este `if` é só
        // uma rede de segurança para não perder o grupo silenciosamente.
        if let Some(g) = new_group_slot.take() {
            rebuilt.push(g);
        }

        self.groups = rebuilt;
        self.normalize_groups();
        Some(new_group_id)
    }

    /// RF-2.20 (`tab.move_to_group`): move `tab` pro **fim** de `group`, um
    /// grupo já existente. Conveniência de [`Self::move_tab_to_group_at`]
    /// com a posição resolvida aqui (o chamador do menu não tem como saber
    /// "quantas abas o grupo tem agora" sem consultar de volta).
    pub fn move_tab_to_group(&mut self, tab: TabId, group: GroupId) -> bool {
        let Some(g) = self.group(group) else {
            return false;
        };
        let pos = g.tabs().len();
        self.move_tab_to_group_at(tab, group, pos)
    }

    /// RF-1.16/RF-2.18 (arraste entre grupos, F3 etapa 6): move `tab` pra
    /// dentro de `group`, um grupo já existente (implícito ou explícito),
    /// na posição `pos` dentro dele -- mesma convenção de índice que
    /// `move_tab`/`Group::move_within` (posição entre as abas
    /// **restantes**, saturando no fim). Diferente de `move_tab` -- que só
    /// reordena **dentro** do mesmo grupo, de propósito (ADR-0006) --, este
    /// cruza fronteira de grupo: o grupo de origem some se ficar vazio e
    /// dois runs implícitos adjacentes se fundem, mesma limpeza de
    /// `close_tab` (`normalize_groups`). Soltar sobre grupo colapsado
    /// (ADR-0021 §4) não tem tratamento especial: a aba entra normalmente,
    /// só não aparece na trilha porque o grupo está colapsado. `false` se
    /// `tab` ou `group` não existem, ou se `tab` já está em `group` e a
    /// posição não mudaria (no-op, não erro).
    pub fn move_tab_to_group_at(&mut self, tab: TabId, group: GroupId, pos: usize) -> bool {
        if self.tab(tab).is_none() || self.group(group).is_none() {
            return false;
        }
        let Some(from_index) = self
            .groups
            .iter()
            .position(|g| g.position_of(tab).is_some())
        else {
            return false;
        };
        if self.groups[from_index].id() == group {
            // Mesma fronteira do `Group::move_within` -- reordenar dentro
            // do próprio grupo é `move_tab`, não isto, mas o arraste
            // resolve o alvo sem saber de antemão se cruzou fronteira ou
            // não, então aceitar e delegar aqui é o caminho mais simples.
            return self.groups[from_index].move_within(tab, pos);
        }
        self.groups[from_index].remove(tab);
        let to_index = self.group_index(group).expect("checado acima");
        self.groups[to_index].insert(pos, tab);
        self.normalize_groups();
        true
    }

    /// RF-1.16, segunda frase (soltar fora de qualquer wrapper): move
    /// `tab` pra um run implícito **novo**, inserido na posição
    /// `group_index` da lista de grupos -- entre os grupos que já estão
    /// lá, na mesma ordem que o layout da barra usou pra calcular
    /// `group_index`. Funde com run implícito adjacente automaticamente
    /// (`normalize_groups`), o mesmo mecanismo de `group_tabs`/`ungroup` --
    /// é o que evita dois runs implícitos ficarem lado a lado se o destino
    /// cair colado num run que já existe. `false` se `tab` não existe.
    pub fn move_tab_to_new_run(&mut self, tab: TabId, group_index: usize) -> bool {
        let Some(from_index) = self
            .groups
            .iter()
            .position(|g| g.position_of(tab).is_some())
        else {
            return false;
        };
        self.groups[from_index].remove(tab);
        self.insert_in_new_run(tab, group_index);
        true
    }

    /// Núcleo de [`Self::move_tab_to_new_run`] e do `NewRun`/`TrackStart`
    /// de [`Self::unpin_tab`]: `tab` (já fora de qualquer lugar) entra
    /// sozinha num run implícito novo no índice `group_index` (saturando
    /// no fim), e `normalize_groups` funde o que ficar adjacente.
    fn insert_in_new_run(&mut self, tab: TabId, group_index: usize) {
        self.insert_run(&[tab], group_index);
    }

    /// Block version of [`Self::insert_in_new_run`] (ADR-0090 §1,
    /// `InsertAt::NewRun`/`TrackEnd`): `tabs` (already outside any place),
    /// in the given order, enter one new implicit run at `group_index`
    /// (saturating at the end); `normalize_groups` merges what ends up
    /// adjacent. An empty `tabs` changes nothing.
    fn insert_run(&mut self, tabs: &[TabId], group_index: usize) {
        if tabs.is_empty() {
            return;
        }
        let fresh_id = self.fresh_group_id();
        let mut new_group = Group::new_implicit(fresh_id);
        for (offset, &tab) in tabs.iter().enumerate() {
            new_group.insert(offset, tab);
        }
        let insert_at = group_index.min(self.groups.len());
        self.groups.insert(insert_at, new_group);
        self.normalize_groups();
    }

    /// ADR-0086 §1 (RF-21.3): fixa `id` em `pinned[pos]` (saturando no
    /// fim). A aba sai do grupo dela -- grupo vazio é removido e runs
    /// implícitos vizinhos se fundem (`normalize_groups`, RF-2.7). Não
    /// ativa nem desativa nada. `false` se a aba não existe ou já é
    /// fixada.
    pub fn pin_tab(&mut self, id: TabId, pos: usize) -> bool {
        if self.tab(id).is_none() || self.is_pinned(id) {
            return false;
        }
        let Some(group_index) = self.groups.iter().position(|g| g.position_of(id).is_some()) else {
            return false;
        };
        self.groups[group_index].remove(id);
        let pos = pos.min(self.pinned.len());
        self.pinned.insert(pos, id);
        self.normalize_groups();
        true
    }

    /// ADR-0086 §1 (RF-21.10): tira `id` da zona e a põe na trilha, em
    /// `target`. `IntoGroup`/`NewRun` têm a semântica de
    /// [`Self::move_tab_to_group_at`]/[`Self::move_tab_to_new_run`];
    /// `TrackStart` é um run implícito novo na frente de todos os grupos
    /// (se o primeiro já for implícito, `normalize_groups` os funde e a aba
    /// fica no início da trilha). Não muda a aba ativa -- só, se a
    /// desafixada **for** a ativa e cair em grupo colapsado, o grupo
    /// expande, para a ativa nunca ficar fora da trilha (RF-2.17). `false`
    /// se a aba não é fixada, ou se o grupo de `IntoGroup` não existe (nada
    /// muda).
    pub fn unpin_tab(&mut self, id: TabId, target: UnpinTarget) -> bool {
        let Some(pin_pos) = self.pinned.iter().position(|&t| t == id) else {
            return false;
        };
        if let UnpinTarget::IntoGroup { group, .. } = target
            && self.group(group).is_none()
        {
            return false;
        }
        self.pinned.remove(pin_pos);
        match target {
            UnpinTarget::TrackStart => self.insert_in_new_run(id, 0),
            UnpinTarget::NewRun { group_index } => self.insert_in_new_run(id, group_index),
            UnpinTarget::IntoGroup { group, pos } => {
                let index = self.group_index(group).expect("checado acima");
                self.groups[index].insert(pos, id);
                self.normalize_groups();
            }
        }
        if self.active_tab == Some(id)
            && let Some(group) = self.group_of_tab(id).and_then(|g| self.group_mut(g))
        {
            group.set_last_active(id);
            group.set_collapsed(false);
        }
        true
    }

    /// ADR-0086 §1 (RF-21.11): reordena dentro da zona. `pos` é clampado
    /// -- além da borda a aba **para na borda**, nunca atravessa para a
    /// trilha. `false` se `id` não é fixada. A reordenação por teclado
    /// (RF-1.17) usa isto quando a ativa é fixada.
    pub fn move_pinned(&mut self, id: TabId, pos: usize) -> bool {
        let Some(from) = self.pinned.iter().position(|&t| t == id) else {
            return false;
        };
        let pos = pos.min(self.pinned.len() - 1);
        if from != pos {
            self.pinned.remove(from);
            self.pinned.insert(pos, id);
        }
        true
    }

    /// RF-2.19 (arraste do rótulo do grupo, F3 etapa 6): reordena `id`
    /// para a posição `pos` na lista de grupos -- mesma convenção de
    /// índice de `move_tab_to_group_at`, posição entre os grupos
    /// **restantes**, saturando no fim. Grupos não aninham (ADR-0006):
    /// isto só reordena o `Vec<Group>` de nível superior, nunca move um
    /// grupo pra dentro de outro. Pode deixar dois runs implícitos
    /// adjacentes (ex.: mover um grupo explícito de entre dois implícitos
    /// pra fora deles) -- `normalize_groups` funde. `false` se `id` não
    /// existe.
    pub fn move_group(&mut self, id: GroupId, pos: usize) -> bool {
        let Some(from) = self.group_index(id) else {
            return false;
        };
        let pos = pos.min(self.groups.len() - 1);
        if from != pos {
            let group = self.groups.remove(from);
            self.groups.insert(pos, group);
        }
        self.normalize_groups();
        true
    }

    /// RF-2.6: desagrupa. As abas voltam a um run implícito na posição
    /// onde o grupo estava, fundido com vizinhos implícitos se houver
    /// (ADR-0020 §1, "Fusão"). `false` sobre grupo implícito ou `id`
    /// inexistente.
    pub fn ungroup(&mut self, id: GroupId) -> bool {
        let Some(index) = self.group_index(id) else {
            return false;
        };
        if self.groups[index].is_implicit() {
            return false;
        }
        let group = self.groups.remove(index);
        let tabs = group.into_tabs();
        if !tabs.is_empty() {
            let new_id = self.fresh_group_id();
            self.groups.insert(index, implicit_group_from(new_id, tabs));
        }
        self.normalize_groups();
        true
    }

    /// Invariantes de run implícito (ADR-0020 §1, riscos "run vazio
    /// sobrevivendo" e "dois runs adjacentes não se fundirem"): nenhum
    /// grupo (implícito ou explícito, RF-2.7) fica vazio depois de uma
    /// operação, e dois runs implícitos nunca ficam lado a lado. Chamada
    /// ao fim de toda operação que pode alterar a lista de grupos.
    fn normalize_groups(&mut self) {
        self.groups.retain(|g| !g.is_empty());
        let mut i = 0;
        while i + 1 < self.groups.len() {
            if self.groups[i].is_implicit() && self.groups[i + 1].is_implicit() {
                let right = self.groups.remove(i + 1);
                let right_last_active = right.last_active();
                let right_tabs = right.into_tabs();
                {
                    let left = &mut self.groups[i];
                    for t in right_tabs {
                        let p = left.tabs().len();
                        left.insert(p, t);
                    }
                }
                if self.groups[i].last_active().is_none()
                    && let Some(active) = right_last_active
                {
                    self.groups[i].set_last_active(active);
                }
                // não incrementa `i`: reexamina o mesmo índice, para o
                // caso raro de três runs ficarem adjacentes de uma vez.
            } else {
                i += 1;
            }
        }
    }
}

fn next_group_id(counter: &mut u32) -> GroupId {
    let id = GroupId::new(*counter);
    *counter += 1;
    id
}

/// De um grupo colapsado, a aba que a escada ativa: a última visitada
/// (ADR-0020 §6), senão a primeira.
fn collapsed_group_target(group: &Group) -> Option<TabId> {
    group
        .last_active()
        .or_else(|| group.tabs().first().copied())
}

fn implicit_group_from(id: GroupId, tabs: Vec<TabId>) -> Group {
    let mut g = Group::new_implicit(id);
    for t in tabs {
        let p = g.tabs().len();
        g.insert(p, t);
    }
    g
}

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pane::PaneState;

    /// ADR-0037 §1: as três formas de criar aba nascem sempre `Running` --
    /// só a restauração de sessão (F5 etapa 4) produz `NotStarted`.
    #[test]
    fn tabs_created_through_the_workspace_are_always_running() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.new_tab(None, "bash", None, 0);
        assert_eq!(
            ws.tab(a).unwrap().panes().focused().state(),
            PaneState::Running
        );
        assert_eq!(
            ws.tab(b).unwrap().panes().focused().state(),
            PaneState::Running
        );
    }

    /// ADR-0037 §1/F5 etapa 4: `new_tab_not_started` é o único caminho que
    /// produz `NotStarted` -- e, ao contrário de `new_tab`, não ativa a
    /// aba criada (a aba ativa da restauração é decidida separadamente).
    #[test]
    fn new_tab_not_started_creates_without_activating() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.new_tab_not_started(None, "bash", None, 1);
        assert_eq!(
            ws.tab(b).unwrap().panes().focused().state(),
            PaneState::NotStarted
        );
        assert_eq!(ws.active_tab(), Some(a));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), vec![a, b]);
    }

    fn tab_ids(ws: &Workspace) -> Vec<TabId> {
        ws.tabs.iter().map(Tab::id).collect()
    }

    // ---------------------------------------------------------------
    // PRD-025 (ADR-0107 section 2): criar aba sem ativar
    // ---------------------------------------------------------------

    /// `append_tab_with(false)` cria no mesmo lugar de `tab.new` -- o fim do
    /// grupo da aba ativa -- e deixa a ativa onde estava; o `MRU` do grupo
    /// também não anda.
    #[test]
    fn append_tab_without_activating_joins_the_group_of_the_active_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a, b], "g", GroupColor::Red).unwrap();
        ws.activate_tab(a);

        let n = ws.append_tab_with("zsh", None, false);

        assert_invariants(&ws);
        assert_eq!(ws.active_tab(), Some(a));
        assert_eq!(track(&ws), [a, b, n, c]);
        assert_eq!(ws.group_of_tab(n), Some(group));
        assert_eq!(ws.group(group).unwrap().last_active(), Some(a));
    }

    /// The same tab, created active, is where the inactive one went: only
    /// the activation differs.
    #[test]
    fn the_inactive_and_the_active_creation_place_the_tab_alike() {
        let build = || {
            let mut ws = Workspace::new();
            let a = ws.append_tab("zsh", None);
            let b = ws.append_tab("zsh", None);
            ws.group_tabs(&[a], "g", GroupColor::Red).unwrap();
            ws.activate_tab(b);
            ws
        };
        let mut quiet = build();
        let mut loud = build();
        let q = quiet.append_tab_with("zsh", None, false);
        let l = loud.append_tab("zsh", None);
        assert_eq!(q, l);
        assert_eq!(track(&quiet), track(&loud));
        assert_eq!(quiet.groups().len(), loud.groups().len());
        assert_eq!(loud.active_tab(), Some(l));
        assert_ne!(quiet.active_tab(), Some(q));
    }

    /// With a group, the tab goes to the **end** of it, collapsed or not, and
    /// a collapsed group stays collapsed (nothing activated it).
    #[test]
    fn new_tab_without_activating_goes_to_the_end_of_the_given_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a, b], "g", GroupColor::Red).unwrap();
        ws.activate_tab(c);
        ws.collapse_group(group, true);
        assert!(ws.group(group).unwrap().is_collapsed());
        let len = ws.group(group).unwrap().tabs().len();

        let n = ws.new_tab_with(Some(group), "zsh", None, len, false);

        assert_invariants(&ws);
        assert_eq!(ws.active_tab(), Some(c));
        assert_eq!(track(&ws), [a, b, n, c]);
        assert_eq!(ws.group(group).unwrap().tabs(), [a, b, n]);
        assert!(ws.group(group).unwrap().is_collapsed());
    }

    /// With a pinned active tab the tab goes to the end of the track, like
    /// `tab.new`, and the pinned one stays active.
    #[test]
    fn append_tab_without_activating_from_a_pinned_tab_goes_to_the_track_end() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "g", GroupColor::Red).unwrap();
        ws.pin_tab(p, 0);
        ws.activate_tab(p);

        let n = ws.append_tab_with("zsh", None, false);

        assert_invariants(&ws);
        assert_eq!(ws.active_tab(), Some(p));
        assert_eq!(ws.pinned(), [p]);
        assert_eq!(track(&ws), [a, n]);
        assert_eq!(ws.groups().len(), 2);
    }

    /// An inactive creation in a workspace with no active tab still leaves it
    /// with one.
    #[test]
    fn the_first_tab_is_active_even_when_created_inactive() {
        let mut ws = Workspace::new();
        let a = ws.append_tab_with("zsh", None, false);
        assert_eq!(ws.active_tab(), Some(a));
        let b = ws.append_ungrouped_tab_with("zsh", None, false);
        assert_eq!(ws.active_tab(), Some(a));
        assert_eq!(order(&ws), [a, b]);
    }

    // ---------------------------------------------------------------
    // RF-2.21: group.next / group.prev
    // ---------------------------------------------------------------

    /// Cenário base do requisito: dois grupos, e o gesto vai para o outro
    /// ativando **a última aba visitada dele**, não a primeira.
    #[test]
    fn next_group_activates_the_groups_last_visited_tab() {
        let mut ws = Workspace::new();
        let a1 = ws.append_tab("zsh", None);
        let a2 = ws.append_tab("zsh", None);
        let b1 = ws.append_tab("zsh", None);
        let b2 = ws.append_tab("zsh", None);
        let a = ws.group_tabs(&[a1, a2], "api", GroupColor::Red).unwrap();
        let b = ws.group_tabs(&[b1, b2], "web", GroupColor::Blue).unwrap();

        // Visita b2, depois volta para o grupo "api".
        ws.activate_tab(b2);
        ws.activate_tab(a1);
        assert_eq!(ws.group_of_tab(a1), Some(a));

        assert_eq!(ws.next_group(), Some(b2));
        assert_eq!(ws.active_tab(), Some(b2));
        assert_eq!(ws.group_of_tab(b2), Some(b));
    }

    /// `last_active` `None` -- grupo nunca visitado -- cai na primeira aba
    /// dele (ADR-0020 §6).
    #[test]
    fn next_group_falls_back_to_the_first_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b1 = ws.append_tab("zsh", None);
        let b2 = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        let b = ws.group_tabs(&[b1, b2], "web", GroupColor::Blue).unwrap();

        // Grupo recém-criado nasce sem MRU (`group_tabs` não visita nada):
        // o gesto tem de cair na primeira aba dele.
        ws.activate_tab(a);
        assert_eq!(ws.group(b).unwrap().last_active(), None);
        assert_eq!(ws.next_group(), Some(b1));

        // Segundo caso do requisito: MRU gravado e depois **fechado**. O
        // campo cai para `None` e o gesto volta à primeira aba.
        ws.activate_tab(b2);
        ws.activate_tab(a);
        assert_eq!(ws.group(b).unwrap().last_active(), Some(b2));
        ws.close_tab(b2);
        ws.activate_tab(a);
        assert_eq!(ws.group(b).unwrap().last_active(), None);
        assert_eq!(ws.next_group(), Some(b1));
    }

    /// Grupo colapsado é **pulado**: navegar não expande nada (ADR-0020 §6).
    #[test]
    fn group_navigation_skips_a_collapsed_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let ga = ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        let gb = ws.group_tabs(&[b], "web", GroupColor::Blue).unwrap();
        let gc = ws.group_tabs(&[c], "db", GroupColor::Green).unwrap();
        ws.collapse_group(gb, true);
        ws.activate_tab(a);

        assert_eq!(ws.next_group(), Some(c));
        assert_eq!(ws.group_of_tab(c), Some(gc));
        assert!(ws.group(gb).unwrap().is_collapsed());

        // E de volta, circulando por cima do colapsado outra vez.
        assert_eq!(ws.next_group(), Some(a));
        assert_eq!(ws.group_of_tab(a), Some(ga));
    }

    /// Circula nas duas direções, e `prev_group` é o inverso exato de
    /// `next_group` com três grupos.
    #[test]
    fn group_navigation_wraps_both_ways() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        ws.group_tabs(&[b], "web", GroupColor::Blue).unwrap();
        ws.group_tabs(&[c], "db", GroupColor::Green).unwrap();

        ws.activate_tab(a);
        assert_eq!(ws.next_group(), Some(b));
        assert_eq!(ws.next_group(), Some(c));
        assert_eq!(ws.next_group(), Some(a));

        assert_eq!(ws.prev_group(), Some(c));
        assert_eq!(ws.prev_group(), Some(b));
        assert_eq!(ws.prev_group(), Some(a));
    }

    /// Abas soltas contam como grupo: o run implícito do ADR-0006 é um
    /// destino de `group.next` como qualquer outro -- senão "voltar para as
    /// abas soltas" não teria gesto.
    #[test]
    fn group_navigation_includes_the_implicit_run() {
        let mut ws = Workspace::new();
        let solta = ws.append_tab("zsh", None);
        let agrupada = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[agrupada], "api", GroupColor::Red).unwrap();
        ws.activate_tab(agrupada);

        assert_eq!(ws.next_group(), Some(solta));
        assert!(
            ws.group(ws.group_of_tab(solta).unwrap())
                .unwrap()
                .is_implicit()
        );
        assert_eq!(ws.next_group(), Some(agrupada));
        assert_eq!(ws.group_of_tab(agrupada), Some(grupo));
    }

    /// Workspace vazio e workspace com todo grupo colapsado não têm
    /// destino: o gesto é no-op, não pânico.
    #[test]
    fn group_navigation_without_a_destination_is_a_noop() {
        let mut vazio = Workspace::new();
        assert_eq!(vazio.next_group(), None);
        assert_eq!(vazio.prev_group(), None);

        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        ws.collapse_group(grupo, true);
        assert_eq!(ws.next_group(), None);
        assert_eq!(ws.prev_group(), None);
    }

    /// Fechar a única aba visível com outras dentro de grupo colapsado não
    /// deixa o workspace sem aba ativa (o que fechava a janela): a escada
    /// cai no grupo colapsado e ativar a aba dele o expande (RF-2.17).
    #[test]
    fn closing_the_last_visible_tab_falls_back_to_a_collapsed_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        let solta = ws.append_ungrouped_tab("zsh", None);
        ws.collapse_group(grupo, true);
        assert_eq!(ws.active_tab(), Some(solta));

        assert_eq!(ws.close_tab(solta), Some(a));
        assert_eq!(ws.active_tab(), Some(a));
        assert!(!ws.group(grupo).unwrap().is_collapsed());
    }

    /// Com um único grupo navegável, circular volta para ele mesmo e a aba
    /// ativa não muda -- o gesto não pode, por exemplo, cair na primeira
    /// aba do grupo e perder o lugar do usuário.
    #[test]
    fn group_navigation_with_a_single_group_keeps_the_active_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.group_tabs(&[a, b], "api", GroupColor::Red).unwrap();
        ws.activate_tab(b);

        assert_eq!(ws.next_group(), Some(b));
        assert_eq!(ws.active_tab(), Some(b));
    }

    /// Sem aba ativa, o gesto entra pela ponta -- primeiro grupo indo para
    /// frente, último indo para trás.
    #[test]
    fn group_navigation_without_an_active_tab_enters_from_the_edge() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        ws.group_tabs(&[b], "web", GroupColor::Blue).unwrap();

        let mut indo = ws.clone();
        indo.active_tab = None;
        assert_eq!(indo.next_group(), Some(a));

        let mut voltando = ws.clone();
        voltando.active_tab = None;
        assert_eq!(voltando.prev_group(), Some(b));
    }

    /// A navegação atualiza o MRU do grupo de destino, então voltar para
    /// ele depois cai onde o usuário estava -- e não na primeira aba.
    #[test]
    fn group_navigation_updates_the_destination_mru() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b1 = ws.append_tab("zsh", None);
        let b2 = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        let b = ws.group_tabs(&[b1, b2], "web", GroupColor::Blue).unwrap();

        ws.activate_tab(b2);
        ws.activate_tab(a);
        ws.next_group();
        assert_eq!(ws.group(b).unwrap().last_active(), Some(b2));
    }

    // ---------------------------------------------------------------
    // RF-2.17: ativar aba de grupo colapsado expande o grupo
    // ---------------------------------------------------------------

    #[test]
    fn activating_a_hidden_tab_expands_its_group() {
        let mut ws = Workspace::new();
        let fora = ws.append_tab("zsh", None);
        let dentro = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[dentro], "api", GroupColor::Red).unwrap();
        ws.activate_tab(fora);
        ws.collapse_group(grupo, true);
        assert!(ws.group(grupo).unwrap().is_collapsed());
        assert!(!ws.navigable_order().any(|id| id == dentro));

        assert!(ws.activate_tab(dentro));
        assert!(!ws.group(grupo).unwrap().is_collapsed());
        assert_eq!(ws.active_tab(), Some(dentro));
        // Expandido, a aba volta à ordem navegável -- que é a invariante
        // que o requisito protege: a aba ativa nunca fica fora da trilha.
        assert!(ws.navigable_order().any(|id| id == dentro));
    }

    #[test]
    fn expanding_a_group_selects_its_first_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let fora = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[a, b], "api", GroupColor::Red).unwrap();
        ws.activate_tab(b);
        ws.collapse_group(grupo, true);
        assert_ne!(ws.active_tab(), Some(a));

        assert!(ws.collapse_group(grupo, false));
        assert!(!ws.group(grupo).unwrap().is_collapsed());
        assert_eq!(ws.active_tab(), Some(a));
        let _ = fora;
    }

    /// ADR-0111 section 1: expanding in place is not a visit. `a [G: b c] d`
    /// with `a` active, `c` the last visited tab of G, and activity and bell
    /// lit on `b` (the first tab of G): nothing of that changes.
    #[test]
    fn expanding_in_place_keeps_the_active_tab_the_indicators_and_the_group_mru() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let d = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b, c], "g", GroupColor::Blue).unwrap();
        ws.activate_tab(c);
        ws.activate_tab(a);
        assert!(ws.collapse_group(group, true));
        ws.tab_mut(b).unwrap().mark_activity();
        ws.tab_mut(b).unwrap().mark_bell();
        assert_eq!(ws.group(group).unwrap().last_active(), Some(c));

        // The local expansion on a copy, for the order to compare with.
        let mut local = ws.clone();
        assert!(local.collapse_group(group, false));

        assert!(ws.expand_group_in_place(group));
        assert!(!ws.group(group).unwrap().is_collapsed());
        assert_eq!(ws.active_tab(), Some(a));
        assert!(ws.tab(b).unwrap().activity());
        assert!(ws.tab(b).unwrap().bell());
        assert_eq!(ws.group(group).unwrap().last_active(), Some(c));
        assert_eq!(ws.track_order().collect::<Vec<_>>(), [a, b, c, d]);
        assert_eq!(
            ws.track_order().collect::<Vec<_>>(),
            local.track_order().collect::<Vec<_>>()
        );
        assert_eq!(
            ws.visual_order().collect::<Vec<_>>(),
            local.visual_order().collect::<Vec<_>>()
        );
        assert_eq!(
            ws.navigable_order().collect::<Vec<_>>(),
            local.navigable_order().collect::<Vec<_>>()
        );
        // The local expansion is the visit this one is not.
        assert_eq!(local.active_tab(), Some(b));
        assert!(!local.tab(b).unwrap().activity());
    }

    #[test]
    fn expanding_in_place_changes_nothing_when_there_is_nothing_to_expand() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b], "g", GroupColor::Blue).unwrap();
        ws.activate_tab(a);

        // Already expanded: `true`, and the active tab stays.
        let before = ws.clone();
        assert!(ws.expand_group_in_place(group));
        assert_eq!(ws, before);

        // Implicit group and unknown id: `false`.
        let implicit = ws.group_of_tab(a).unwrap();
        assert!(!ws.expand_group_in_place(implicit));
        assert!(!ws.expand_group_in_place(GroupId::new(99)));
        assert_eq!(ws, before);
    }

    /// Regressão do laço que a regra do RF-2.17 poderia criar: colapsar um
    /// grupo move o foco (escada do RF-1.5), e se essa escada devolvesse
    /// uma aba do próprio grupo, `activate_tab` o expandiria de volta --
    /// colapso viraria no-op.
    #[test]
    fn collapsing_the_active_group_does_not_expand_it_back() {
        let mut ws = Workspace::new();
        let dentro = ws.append_tab("zsh", None);
        let fora = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[dentro], "api", GroupColor::Red).unwrap();
        ws.activate_tab(dentro);

        assert!(ws.collapse_group(grupo, true));
        assert!(ws.group(grupo).unwrap().is_collapsed());
        assert_eq!(ws.active_tab(), Some(fora));
    }

    /// Colapsar o único grupo com abas deixa o workspace sem aba
    /// alcançável, e isso também não pode expandir nada.
    #[test]
    fn collapsing_the_only_group_leaves_no_active_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let grupo = ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        ws.activate_tab(a);

        assert!(ws.collapse_group(grupo, true));
        assert!(ws.group(grupo).unwrap().is_collapsed());
        assert_eq!(ws.active_tab(), None);
    }

    #[test]
    fn new_tab_becomes_active_and_appends() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        assert_eq!(ws.active_tab(), Some(b));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b]);
    }

    /// Bug relatado: o botão "+" global criava a aba dentro do grupo da
    /// aba ativa, porque ele passava por `append_tab`. A aba tem de
    /// nascer fora de qualquer grupo explícito, no fim da barra.
    #[test]
    fn append_ungrouped_tab_escapes_the_active_tabs_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "servidor", GroupColor::Red).unwrap();
        assert_eq!(ws.group_of_tab(a), Some(group));

        let b = ws.append_ungrouped_tab("zsh", None);
        assert_eq!(ws.active_tab(), Some(b));
        assert_ne!(ws.group_of_tab(b), Some(group));
        let b_group = ws.group_of_tab(b).unwrap();
        assert!(ws.group(b_group).unwrap().is_implicit());
        // Fim da barra, depois do grupo -- não antes dele.
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b]);
    }

    /// Duas abas do botão global seguidas ficam no **mesmo** run
    /// implícito, não em um run novo cada -- senão a barra acumularia
    /// grupos vazios de sentido a cada clique.
    #[test]
    fn append_ungrouped_tab_reuses_the_trailing_implicit_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "servidor", GroupColor::Red).unwrap();
        let b = ws.append_ungrouped_tab("zsh", None);
        let c = ws.append_ungrouped_tab("zsh", None);
        assert_eq!(ws.group_of_tab(b), ws.group_of_tab(c));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b, c]);
    }

    /// Sem grupo explícito nenhum, o botão global não deve fatiar o run
    /// implícito que já existe: a aba entra nele, no fim.
    #[test]
    fn append_ungrouped_tab_on_a_plain_workspace_stays_in_one_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_ungrouped_tab("zsh", None);
        assert_eq!(ws.group_of_tab(a), ws.group_of_tab(b));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b]);
    }

    #[test]
    fn new_tab_inherits_given_cwd() {
        let mut ws = Workspace::new();
        let id = ws.append_tab("zsh", Some(PathBuf::from("/home/user/projeto")));
        assert_eq!(
            ws.tab(id).unwrap().cwd(),
            Some(&PathBuf::from("/home/user/projeto"))
        );
    }

    // Invariante do ADR-0006: todo TabId está em exatamente um grupo.
    #[test]
    fn every_tab_is_in_exactly_one_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);

        let mut seen = Vec::new();
        for group in ws.groups() {
            seen.extend_from_slice(group.tabs());
        }
        seen.sort_by_key(|id| id.get());
        let mut expected = [a, b, c];
        expected.sort_by_key(|id| id.get());
        assert_eq!(seen, expected);
    }

    // Invariante do ADR-0006: ordem total, sem lacunas.
    #[test]
    fn order_is_total_and_gapless() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_of_tab(a);
        let b = ws.new_tab(group, "zsh", None, 1);
        let c = ws.new_tab(group, "zsh", None, 1); // inserida entre a e b
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, c, b]);
    }

    // Cenário de aceite do PRD-001: "foco após fechar".
    #[test]
    fn closing_active_tab_focuses_next_sibling() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        ws.activate_tab(b);

        let active = ws.close_tab(b);
        assert_eq!(active, Some(c));
        assert_eq!(tab_ids(&ws), [a, c]);
    }

    #[test]
    fn closing_active_last_tab_focuses_previous_sibling() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.activate_tab(b);

        let active = ws.close_tab(b);
        assert_eq!(active, Some(a));
    }

    #[test]
    fn closing_last_tab_leaves_workspace_without_active_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        assert_eq!(ws.close_tab(a), None);
        assert!(ws.tab(a).is_none());
        assert!(ws.groups().is_empty(), "run implícito vazio não sobrevive");
    }

    #[test]
    fn closing_inactive_tab_keeps_focus() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.activate_tab(a);

        let active = ws.close_tab(b);
        assert_eq!(active, Some(a));
    }

    // ADR-0020 §3, nível 3/4: fechar a última aba de um grupo foca o
    // grupo adjacente, seguinte antes de anterior.
    #[test]
    fn closing_last_tab_of_group_focuses_next_group_first() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None); // um run implícito só: [a, b]
        // divide o run: "left"=[a] explícito, [b] continua implícito
        let group_a = ws.group_tabs(&[a], "left", GroupColor::Blue).unwrap();
        ws.activate_tab(a);

        // fecha a única aba do grupo "left": deve pular pro run seguinte (b)
        let active = ws.close_tab(a);
        assert_eq!(active, Some(b));
        assert!(ws.group(group_a).is_none());
    }

    #[test]
    fn closing_last_tab_of_last_group_focuses_previous_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let group_b = ws.group_tabs(&[b], "right", GroupColor::Blue).unwrap();
        ws.activate_tab(b);

        let active = ws.close_tab(b);
        assert_eq!(active, Some(a));
        assert!(ws.group(group_b).is_none());
    }

    #[test]
    fn move_tab_reorders_within_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);

        assert!(ws.move_tab(c, 0));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [c, a, b]);
    }

    #[test]
    fn move_unknown_tab_is_noop() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        assert!(!ws.move_tab(TabId::new(999), 0));
    }

    #[test]
    fn next_and_prev_tab_wrap_around() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.activate_tab(a);

        assert_eq!(ws.next_tab(), Some(b));
        assert_eq!(ws.next_tab(), Some(a));
        assert_eq!(ws.prev_tab(), Some(b));
    }

    #[test]
    fn activating_tab_clears_indicators() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.tab_mut(b).unwrap().mark_activity();
        ws.tab_mut(b).unwrap().mark_bell();
        ws.activate_tab(a); // não é b: não deveria afetar b

        assert!(ws.tab(b).unwrap().activity());
        ws.activate_tab(b);
        assert!(!ws.tab(b).unwrap().activity());
        assert!(!ws.tab(b).unwrap().bell());
    }

    #[test]
    fn activating_tab_updates_group_last_active() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let group = ws.group_of_tab(a).unwrap();
        ws.activate_tab(b);
        assert_eq!(ws.group(group).unwrap().last_active(), Some(b));
        ws.activate_tab(a);
        assert_eq!(ws.group(group).unwrap().last_active(), Some(a));
    }

    #[test]
    fn goto_navigable_index_matches_tab_goto_n() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        assert_eq!(ws.tab_at_navigable_index(0), Some(a));
        assert_eq!(ws.activate_navigable_index(1), Some(b));
        assert_eq!(ws.active_tab(), Some(b));
        assert_eq!(ws.tab_at_navigable_index(2), None);
    }

    // Invariante do ADR-0020: navigable_order() é sempre subsequência de
    // visual_order().
    #[test]
    fn navigable_order_is_subsequence_of_visual_order() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b, c], "g", GroupColor::Blue).unwrap();
        ws.collapse_group(group, true);

        let visual: Vec<TabId> = ws.visual_order().collect();
        let navigable: Vec<TabId> = ws.navigable_order().collect();
        assert_eq!(navigable, [a]);

        let mut vi = visual.iter();
        assert!(navigable.iter().all(|n| vi.any(|v| v == n)));
    }

    // Cenário de aceite (RF-2.15): next/prev pulam abas de grupo colapsado.
    #[test]
    fn next_and_prev_tab_skip_collapsed_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b], "col", GroupColor::Blue).unwrap();
        ws.collapse_group(group, true);
        ws.activate_tab(a);

        assert_eq!(ws.next_tab(), Some(c));
        assert_eq!(ws.next_tab(), Some(a));
        assert_eq!(ws.prev_tab(), Some(c));
    }

    // Cenário de aceite: colapso remove da navegação.
    #[test]
    fn collapsed_group_tabs_are_not_navigable() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let d = ws.append_tab("zsh", None);
        let e = ws.append_tab("zsh", None);
        let expanded = ws.group_tabs(&[a, b, c], "exp", GroupColor::Blue).unwrap();
        let collapsed = ws.group_tabs(&[d, e], "col", GroupColor::Green).unwrap();
        ws.collapse_group(collapsed, true);

        assert!(ws.group(expanded).unwrap().tabs().len() == 3);
        assert_eq!(ws.navigable_order().collect::<Vec<_>>(), [a, b, c]);
    }

    // Cenário de aceite: colapso desloca o foco.
    #[test]
    fn collapsing_group_with_active_tab_moves_focus_out() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group_bc = ws.group_tabs(&[b, c], "bc", GroupColor::Blue).unwrap();
        ws.activate_tab(b);

        assert!(ws.collapse_group(group_bc, true));
        assert_eq!(ws.active_tab(), Some(a));
    }

    #[test]
    fn implicit_group_cannot_collapse_rename_or_recolor() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_of_tab(a).unwrap();
        assert!(!ws.collapse_group(group, true));
        assert!(!ws.rename_group(group, "x"));
        assert!(!ws.set_group_color(group, GroupColor::Blue));
    }

    // Cenário de aceite: agrupar abas não adjacentes -- "grupo no meio da
    // barra", a divisão real de um run implícito (ADR-0020 §1).
    #[test]
    fn group_tabs_forms_group_in_the_middle_of_the_bar() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let d = ws.append_tab("zsh", None);
        let e = ws.append_tab("zsh", None);
        // seleciona 1, 3 e 5 (posições 0, 2, 4): a, c, e
        let group = ws.group_tabs(&[a, c, e], "api", GroupColor::Blue).unwrap();

        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, c, e, b, d]);
        assert_eq!(ws.groups().len(), 2);
        assert_eq!(ws.group(group).unwrap().tabs(), [a, c, e]);
        assert!(ws.group(group).unwrap().is_explicit());
        let remaining_group = ws.group_of_tab(b).unwrap();
        assert_eq!(ws.group(remaining_group).unwrap().tabs(), [b, d]);
        assert!(ws.group(remaining_group).unwrap().is_implicit());
    }

    // Bug real (F3 etapa 6, achado ao investigar animação de colapso que só
    // funcionava pro primeiro grupo): agrupar a partir de um grupo
    // EXPLÍCITO já existente empurrava o grupo novo sempre antes do que
    // sobrava, mesmo quando a aba extraída vinha depois -- invertendo a
    // ordem visual. Grupo explícito não se divide (RF-2.7), mas o novo
    // precisa entrar do lado certo do que sobrou.
    #[test]
    fn group_tabs_from_explicit_source_keeps_relative_order_when_extracting_the_last_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let source = ws.group_tabs(&[a, b], "source", GroupColor::Red).unwrap();

        // extrai a ÚLTIMA aba (b) -- ela vinha depois de a, então o grupo
        // novo tem que ficar depois do que sobrou (source, só com a).
        let extracted = ws.group_tabs(&[b], "extracted", GroupColor::Blue).unwrap();

        assert_eq!(
            ws.groups().iter().map(|g| g.id()).collect::<Vec<_>>(),
            [source, extracted]
        );
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b]);
    }

    #[test]
    fn group_tabs_from_explicit_source_keeps_relative_order_when_extracting_the_first_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let source = ws.group_tabs(&[a, b], "source", GroupColor::Red).unwrap();

        // extrai a PRIMEIRA aba (a) -- o grupo novo fica antes do que
        // sobrou (source, só com b).
        let extracted = ws.group_tabs(&[a], "extracted", GroupColor::Blue).unwrap();

        assert_eq!(
            ws.groups().iter().map(|g| g.id()).collect::<Vec<_>>(),
            [extracted, source]
        );
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b]);
    }

    // Cenário de aceite: cor automática não repete até a última da paleta.
    #[test]
    fn auto_color_does_not_repeat_until_the_palette_is_used() {
        let mut ws = Workspace::new();
        let mut seen = Vec::new();
        for _ in 0..GroupColor::ALL.len() {
            // `None` força um run implícito novo a cada volta (ver o teste
            // abaixo).
            let t = ws.new_tab(None, "zsh", None, 0);
            let color = ws.next_auto_color();
            assert!(!seen.contains(&color), "{color:?} repetiu antes da hora");
            seen.push(color);
            ws.group_tabs(&[t], "g", color).unwrap();
        }
        assert_eq!(seen, GroupColor::ALL);
    }

    // ADR-0020 §5: passado o último grupo da paleta, repete a menos usada,
    // empate no menor índice.
    #[test]
    fn auto_color_repeats_least_used_after_palette_exhausted() {
        let mut ws = Workspace::new();
        for _ in 0..GroupColor::ALL.len() + 1 {
            // `None` força um run implícito novo a cada volta -- se
            // usasse `append_tab`, a aba cairia no grupo explícito que a
            // volta anterior acabou de criar (ela continua ativa).
            let t = ws.new_tab(None, "zsh", None, 0);
            let color = ws.next_auto_color();
            ws.group_tabs(&[t], "g", color).unwrap();
        }
        // 11 grupos, 10 cores: uma cor aparece 2x, as outras 9 uma vez cada.
        let mut counts = [0u32; GroupColor::ALL.len()];
        for g in ws.groups() {
            counts[g.color().unwrap().index()] += 1;
        }
        assert_eq!(counts[0], 2, "empate vai para o menor índice");
        assert_eq!(counts.iter().filter(|&&c| c == 1).count(), 9);
    }

    // Cenário de aceite (RF-2.20): mover aba pra outro grupo cruza
    // fronteira e limpa o run implícito de origem se ele ficar vazio.
    #[test]
    fn move_tab_to_group_crosses_group_boundary() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let dest = ws.group_tabs(&[b], "dest", GroupColor::Blue).unwrap();

        assert!(ws.move_tab_to_group(a, dest));
        assert_eq!(ws.group(dest).unwrap().tabs(), [b, a]);
        // o run implícito de origem ficou vazio e some.
        assert_eq!(ws.groups().len(), 1);
    }

    #[test]
    fn move_tab_to_group_moving_to_own_group_is_a_successful_noop() {
        // Diferente da versão da etapa 5: `move_tab_to_group` agora
        // delega a `move_tab_to_group_at`, que trata "mesmo grupo" como
        // reordenação (`Group::move_within`), não como erro -- mesma
        // convenção de `move_within`, que também devolve `true` quando
        // `from == pos`. Popover de destino já filtra o grupo atual da
        // aba (`move_to_group.rs`), então este caso não chega da UI.
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_of_tab(a).unwrap();
        assert!(ws.move_tab_to_group(a, group));
        assert_eq!(ws.group(group).unwrap().tabs(), [a]);
    }

    #[test]
    fn move_tab_to_group_fails_for_unknown_ids() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "g", GroupColor::Blue).unwrap();
        assert!(!ws.move_tab_to_group(TabId::new(999), group));
        assert!(!ws.move_tab_to_group(a, GroupId::new(999)));
    }

    // Cenário de aceite (RF-1.16/RF-2.18, F3 etapa 6): arraste pra posição
    // arbitrária dentro de um grupo já existente.
    #[test]
    fn move_tab_to_group_at_inserts_in_the_middle() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let c = ws.append_tab("fish", None);
        let dest = ws.group_tabs(&[b, c], "dest", GroupColor::Blue).unwrap();

        assert!(ws.move_tab_to_group_at(a, dest, 1));
        assert_eq!(ws.group(dest).unwrap().tabs(), [b, a, c]);
    }

    #[test]
    fn move_tab_to_group_at_within_same_group_reorders() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let c = ws.append_tab("fish", None);
        let group = ws.group_of_tab(a).unwrap();

        assert!(ws.move_tab_to_group_at(c, group, 0));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [c, a, b]);
    }

    // Cenário de aceite: soltar depois do último grupo cria run implícito
    // novo ali -- o caso real que `tab_bar::drag_target` produz (fora da
    // trilha, à direita de tudo).
    #[test]
    fn move_tab_to_new_run_creates_run_after_the_last_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let group_a = ws.group_tabs(&[a], "a", GroupColor::Blue).unwrap();
        let b = ws.new_tab(Some(group_a), "bash", None, 1); // dentro de "a" por ora

        assert!(ws.move_tab_to_new_run(b, ws.groups().len()));
        assert_eq!(ws.groups().len(), 2);
        let new_run = ws.group_of_tab(b).unwrap();
        assert!(ws.group(new_run).unwrap().is_implicit());
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b]);
        assert_eq!(ws.group(group_a).unwrap().tabs(), [a]);
    }

    // Cenário de aceite: soltar antes do primeiro grupo, quando ele já é
    // implícito, funde no run existente em vez de deixar dois lado a lado.
    #[test]
    fn move_tab_to_new_run_merges_with_adjacent_implicit_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None); // implícito
        let group_a = ws.group_of_tab(a).unwrap();
        let group = ws.group_tabs(&[a], "g", GroupColor::Blue).unwrap();
        // agrupar "a" sozinho não deixa run implícito nenhum pra trás
        // (era o único); recria um segundo run pra ter o que fundir.
        assert!(group != group_a);
        let b = ws.new_tab(Some(group), "bash", None, 1); // dentro de "g" por ora

        // solta "b" na posição 0 (antes do único grupo, que é "g" com a
        // e b -- ainda sem run implícito). Cria um sozinho por ora.
        assert!(ws.move_tab_to_new_run(b, 0));
        assert_eq!(ws.groups().len(), 2);
        let new_run = ws.group_of_tab(b).unwrap();
        assert!(ws.group(new_run).unwrap().is_implicit());

        // solta de novo na posição 0: agora já existe um run implícito
        // ali (o "new_run" recém-criado) -- deve fundir, não duplicar.
        let c = ws.new_tab(Some(group), "fish", None, 0);
        assert!(ws.move_tab_to_new_run(c, 0));
        assert_eq!(ws.groups().len(), 2);
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [c, b, a]);
    }

    // Cenário de aceite (RF-2.19): arrastar o rótulo do grupo reordena a
    // lista de grupos.
    #[test]
    fn move_group_reorders_group_list() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("bash", None);
        let g1 = ws.group_tabs(&[a], "g1", GroupColor::Blue).unwrap();
        let g2 = ws.group_tabs(&[b], "g2", GroupColor::Green).unwrap();

        assert!(ws.move_group(g2, 0));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [b, a]);
        assert_eq!(
            ws.groups().iter().map(|g| g.id()).collect::<Vec<_>>(),
            [g2, g1]
        );
    }

    #[test]
    fn move_group_merges_adjacent_implicit_runs_left_behind() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None); // implícito
        let b = ws.append_tab("bash", None); // mesmo implícito de a
        let c = ws.new_tab(None, "fish", None, 0); // segundo run implícito
        let group = ws.group_tabs(&[c], "mid", GroupColor::Blue).unwrap();
        // ordem: [implícito: a,b] [mid: c] -- move "mid" pro início,
        // deixando os dois implícitos adjacentes de novo (devem fundir).
        assert!(ws.move_group(group, 0));
        assert_eq!(ws.groups().len(), 2);
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [c, a, b]);
    }

    #[test]
    fn move_group_unknown_id_is_noop() {
        let mut ws = Workspace::new();
        ws.append_tab("zsh", None);
        assert!(!ws.move_group(GroupId::new(999), 0));
    }

    // Cenário de aceite: desagrupar preserva ordem e posição.
    #[test]
    fn ungroup_preserves_order_and_position() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let d = ws.append_tab("zsh", None);
        let e = ws.append_tab("zsh", None);
        // grupo "api" com b,c,d na posição central: já contíguas, então
        // agrupar não reordena nada -- só rotula.
        let group = ws.group_tabs(&[b, c, d], "api", GroupColor::Blue).unwrap();
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b, c, d, e]);

        assert!(ws.ungroup(group));
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b, c, d, e]);
        assert!(ws.group(group).is_none());
        let now_implicit = ws.group_of_tab(b).unwrap();
        assert!(ws.group(now_implicit).unwrap().is_implicit());
    }

    // ADR-0020 §1 "Fusão": desagrupar entre dois runs implícitos produz
    // um run só, não dois.
    #[test]
    fn ungroup_merges_with_adjacent_implicit_runs() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b], "solo", GroupColor::Blue).unwrap();
        assert_eq!(ws.groups().len(), 3); // [a] [solo:b] [c]

        assert!(ws.ungroup(group));
        assert_eq!(ws.groups().len(), 1); // [a,b,c] fundidos
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [a, b, c]);
    }

    // Invariante: nenhum grupo implícito vazio sobrevive, nenhum par
    // implícito fica adjacente, depois de uma sequência de operações.
    #[test]
    fn implicit_run_invariants_hold_after_operation_sequence() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let d = ws.append_tab("zsh", None);

        let g1 = ws.group_tabs(&[b], "g1", GroupColor::Blue).unwrap();
        let g2 = ws.group_tabs(&[d], "g2", GroupColor::Green).unwrap();
        assert_invariants(&ws);

        ws.close_tab(a);
        assert_invariants(&ws);
        ws.ungroup(g1);
        assert_invariants(&ws);
        ws.ungroup(g2);
        assert_invariants(&ws);
        assert_eq!(ws.groups().len(), 1);
        assert_eq!(ws.visual_order().collect::<Vec<_>>(), [b, c, d]);
    }

    /// ADR-0086 §1: toda `TabId` de `tabs` está em exatamente um lugar --
    /// `pinned` ou um `Group` --, e nenhum lugar guarda id que não existe.
    pub(super) fn assert_single_place(ws: &Workspace) {
        let mut places: Vec<TabId> = ws.pinned.clone();
        for group in ws.groups() {
            places.extend_from_slice(group.tabs());
        }
        let mut placed = places.clone();
        placed.sort_by_key(|id| id.get());
        let mut known = tab_ids(ws);
        known.sort_by_key(|id| id.get());
        assert_eq!(
            placed, known,
            "abas fora de lugar ou duplicadas: pinned={:?} groups={:?}",
            ws.pinned, ws.groups
        );
        assert_eq!(ws.visual_order().count(), ws.tabs.len());
        assert_eq!(
            ws.visual_order().collect::<Vec<_>>(),
            ws.pinned()
                .iter()
                .copied()
                .chain(ws.track_order())
                .collect::<Vec<_>>()
        );
    }

    pub(super) fn assert_invariants(ws: &Workspace) {
        assert_single_place(ws);
        assert!(
            ws.groups().iter().all(|g| !g.is_empty()),
            "grupo vazio sobrevivendo: {:?}",
            ws.groups()
        );
        for pair in ws.groups().windows(2) {
            assert!(
                !(pair[0].is_implicit() && pair[1].is_implicit()),
                "dois runs implícitos adjacentes: {:?}",
                ws.groups()
            );
        }
        let visual: Vec<TabId> = ws.visual_order().collect();
        let navigable: Vec<TabId> = ws.navigable_order().collect();
        let mut vi = 0;
        for &n in &navigable {
            while vi < visual.len() && visual[vi] != n {
                vi += 1;
            }
            assert!(vi < visual.len(), "navigable_order não é subsequência");
            vi += 1;
        }
    }

    // ---------------------------------------------------------------
    // ADR-0086 §1: abas fixadas (`Workspace::pinned`)
    // ---------------------------------------------------------------

    fn order(ws: &Workspace) -> Vec<TabId> {
        ws.visual_order().collect()
    }

    fn track(ws: &Workspace) -> Vec<TabId> {
        ws.track_order().collect()
    }

    fn navigable(ws: &Workspace) -> Vec<TabId> {
        ws.navigable_order().collect()
    }

    /// Fixar a única aba de um grupo explícito remove o grupo, e os dois
    /// runs implícitos que ficaram vizinhos se fundem num só.
    #[test]
    fn pin_tab_removes_the_emptied_group_and_merges_neighbouring_runs() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b], "solo", GroupColor::Red).unwrap();
        assert_eq!(ws.groups().len(), 3); // [a] [solo:b] [c]

        assert!(ws.pin_tab(b, 0));
        assert_invariants(&ws);
        assert!(ws.group(group).is_none());
        assert_eq!(ws.groups().len(), 1);
        assert!(ws.groups()[0].is_implicit());
        assert_eq!(ws.pinned(), [b]);
        assert_eq!(track(&ws), [a, c]);
        assert_eq!(order(&ws), [b, a, c]);
        assert_eq!(navigable(&ws), [b, a, c]);
        assert_eq!(ws.group_of_tab(b), None);
        assert!(ws.is_pinned(b));
        assert!(!ws.is_pinned(a));
    }

    /// Fixar a aba ativa não a desativa, e fixar outra não a muda.
    #[test]
    fn pin_tab_keeps_the_active_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        ws.activate_tab(b);

        assert!(ws.pin_tab(b, 0));
        assert_eq!(ws.active_tab(), Some(b));
        assert!(ws.pin_tab(c, 1));
        assert_eq!(ws.active_tab(), Some(b));
        assert_eq!(ws.pinned(), [b, c]);
        assert_eq!(track(&ws), [a]);
        assert_invariants(&ws);
    }

    /// A posição é a da zona, saturando no fim; fixar duas vezes ou um id
    /// que não existe é recusado sem efeito.
    #[test]
    fn pin_tab_inserts_at_the_given_position() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let d = ws.append_tab("zsh", None);

        assert!(ws.pin_tab(a, 0));
        assert!(ws.pin_tab(b, 0));
        assert!(ws.pin_tab(c, 99));
        assert_eq!(ws.pinned(), [b, a, c]);
        assert_eq!(order(&ws), [b, a, c, d]);
        assert_invariants(&ws);

        let before = ws.clone();
        assert!(!ws.pin_tab(a, 0), "já fixada");
        assert!(!ws.pin_tab(TabId::new(999), 0), "inexistente");
        assert_eq!(ws, before);
    }

    /// Fixar a última aba da trilha deixa a trilha vazia e nenhum run
    /// implícito vazio para trás.
    #[test]
    fn pin_tab_of_the_only_track_tab_leaves_an_empty_track() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        assert!(ws.pin_tab(a, 0));
        assert!(ws.groups().is_empty());
        assert_eq!(order(&ws), [a]);
        assert_eq!(ws.active_tab(), Some(a));
        assert_invariants(&ws);
    }

    /// `TrackStart` com o primeiro grupo **explícito**: um run implícito
    /// novo na frente de todos.
    #[test]
    fn unpin_track_start_before_an_explicit_first_group() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b], "g", GroupColor::Blue).unwrap();
        assert!(ws.pin_tab(a, 0));
        assert_eq!(ws.groups().len(), 2); // [g:b] [c]

        assert!(ws.unpin_tab(a, UnpinTarget::TrackStart));
        assert_invariants(&ws);
        assert!(ws.pinned().is_empty());
        assert_eq!(track(&ws), [a, b, c]);
        assert_eq!(order(&ws), [a, b, c]);
        assert_eq!(ws.groups().len(), 3);
        assert!(ws.groups()[0].is_implicit());
        assert_eq!(ws.groups()[0].tabs(), [a]);
        assert_eq!(ws.groups()[1].id(), group);
    }

    /// `TrackStart` com o primeiro grupo **implícito**: funde, e a aba fica
    /// no começo da trilha.
    #[test]
    fn unpin_track_start_merges_into_a_leading_implicit_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        assert!(ws.pin_tab(a, 0));

        assert!(ws.unpin_tab(a, UnpinTarget::TrackStart));
        assert_invariants(&ws);
        assert_eq!(ws.groups().len(), 1);
        assert_eq!(track(&ws), [a, b, c]);
    }

    /// Desafixar não ativa nada: a ativa continua a mesma.
    #[test]
    fn unpin_tab_keeps_the_active_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        assert!(ws.pin_tab(a, 0));
        ws.activate_tab(b);

        assert!(ws.unpin_tab(a, UnpinTarget::TrackStart));
        assert_eq!(ws.active_tab(), Some(b));
    }

    /// Desafixar a ativa para dentro de grupo colapsado expande o grupo --
    /// a ativa nunca fica fora da trilha (RF-2.17).
    #[test]
    fn unpin_active_tab_into_a_collapsed_group_expands_it() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b, c], "g", GroupColor::Blue).unwrap();
        assert!(ws.pin_tab(a, 0));
        ws.collapse_group(group, true);
        ws.activate_tab(a);

        assert!(ws.unpin_tab(a, UnpinTarget::IntoGroup { group, pos: 0 }));
        assert_eq!(ws.active_tab(), Some(a));
        assert!(!ws.group(group).unwrap().is_collapsed());
        assert_eq!(ws.group(group).unwrap().tabs(), [a, b, c]);
        assert_invariants(&ws);
    }

    #[test]
    fn unpin_into_group_inserts_at_the_given_position() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b, c], "g", GroupColor::Blue).unwrap();
        assert!(ws.pin_tab(a, 0));

        assert!(ws.unpin_tab(a, UnpinTarget::IntoGroup { group, pos: 1 }));
        assert_invariants(&ws);
        assert_eq!(ws.group(group).unwrap().tabs(), [b, a, c]);
        assert_eq!(ws.group_of_tab(a), Some(group));
        assert_eq!(order(&ws), [b, a, c]);
        assert!(ws.pinned().is_empty());
    }

    /// Grupo de destino que não existe: recusa sem mudar nada (a aba
    /// continua fixada).
    #[test]
    fn unpin_into_an_unknown_group_changes_nothing() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.append_tab("zsh", None);
        assert!(ws.pin_tab(a, 0));
        let before = ws.clone();

        assert!(!ws.unpin_tab(
            a,
            UnpinTarget::IntoGroup {
                group: GroupId::new(999),
                pos: 0
            }
        ));
        assert_eq!(ws, before);
    }

    #[test]
    fn unpin_new_run_inserts_a_run_at_the_given_index() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b, c], "g", GroupColor::Blue).unwrap();
        assert!(ws.pin_tab(a, 0));
        assert_eq!(ws.groups().len(), 1); // [g:b,c]

        // Depois do único grupo: run implícito novo no fim.
        assert!(ws.unpin_tab(a, UnpinTarget::NewRun { group_index: 1 }));
        assert_invariants(&ws);
        assert_eq!(ws.groups().len(), 2);
        assert_eq!(ws.groups()[0].id(), group);
        assert!(ws.groups()[1].is_implicit());
        assert_eq!(track(&ws), [b, c, a]);
        assert_eq!(order(&ws), [b, c, a]);
        assert!(ws.pinned().is_empty());
    }

    /// `NewRun` colado num run implícito existente funde, como
    /// `move_tab_to_new_run`.
    #[test]
    fn unpin_new_run_merges_with_an_adjacent_implicit_run() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        assert!(ws.pin_tab(a, 0)); // trilha: [b,c] implícito

        assert!(ws.unpin_tab(a, UnpinTarget::NewRun { group_index: 1 }));
        assert_invariants(&ws);
        assert_eq!(ws.groups().len(), 1);
        assert_eq!(track(&ws), [b, c, a]);
    }

    #[test]
    fn unpin_of_a_tab_that_is_not_pinned_is_refused() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let before = ws.clone();
        assert!(!ws.unpin_tab(a, UnpinTarget::TrackStart));
        assert!(!ws.unpin_tab(TabId::new(999), UnpinTarget::TrackStart));
        assert_eq!(ws, before);
    }

    /// Reordena dentro da zona e **para na borda** (RF-21.11): `pos`
    /// além da borda não atravessa para a trilha.
    #[test]
    fn move_pinned_reorders_and_stops_at_the_edge() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..4).map(|_| ws.append_tab("zsh", None)).collect();
        let (a, b, c, d) = (ids[0], ids[1], ids[2], ids[3]);
        assert!(ws.pin_tab(a, 0));
        assert!(ws.pin_tab(b, 1));
        assert!(ws.pin_tab(c, 2));
        assert_eq!(ws.pinned(), [a, b, c]);

        assert!(ws.move_pinned(c, 0));
        assert_eq!(ws.pinned(), [c, a, b]);
        assert!(ws.move_pinned(c, 1));
        assert_eq!(ws.pinned(), [a, c, b]);
        // Além da borda direita: para na última posição da zona.
        assert!(ws.move_pinned(a, 99));
        assert_eq!(ws.pinned(), [c, b, a]);
        assert_eq!(order(&ws), [c, b, a, d]);
        // "pos - 1" a partir de 0, no teclado, vira `saturating_sub`: fica.
        assert!(ws.move_pinned(c, 0));
        assert_eq!(ws.pinned(), [c, b, a]);
        assert_eq!(track(&ws), [d]);
        assert_invariants(&ws);
    }

    #[test]
    fn move_pinned_refuses_a_tab_that_is_not_pinned() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.pin_tab(b, 0);
        let before = ws.clone();
        assert!(!ws.move_pinned(a, 0));
        assert!(!ws.move_pinned(TabId::new(999), 0));
        assert_eq!(ws, before);
    }

    /// As operações de grupo recusam fixada, sem mudar nada (o `Workspace`
    /// inteiro, comparado antes e depois).
    #[test]
    fn group_operations_refuse_a_pinned_tab() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[b], "g", GroupColor::Red).unwrap();
        assert!(ws.pin_tab(a, 0));
        let before = ws.clone();

        assert!(!ws.move_tab(a, 0));
        assert!(!ws.move_tab_to_group(a, group));
        assert!(!ws.move_tab_to_group_at(a, group, 0));
        assert!(!ws.move_tab_to_new_run(a, 0));
        assert_eq!(ws.group_tabs(&[a], "x", GroupColor::Blue), None);
        assert_eq!(ws, before);
        assert_eq!(ws.pinned(), [a]);
        assert_eq!(order(&ws), [a, b, c]);
    }

    /// Colapsar, desagrupar, renomear e recolorir nunca tocam `pinned`.
    #[test]
    fn group_lifecycle_does_not_touch_the_pinned_zone() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        ws.pin_tab(a, 0);
        let group = ws.group_tabs(&[b, c], "g", GroupColor::Red).unwrap();

        assert!(ws.collapse_group(group, true));
        assert_eq!(ws.pinned(), [a]);
        assert!(ws.collapse_group(group, false));
        assert!(ws.rename_group(group, "h"));
        assert!(ws.set_group_color(group, GroupColor::Green));
        assert!(ws.move_group(group, 0));
        assert!(ws.ungroup(group));
        assert_eq!(ws.pinned(), [a]);
        assert_eq!(order(&ws), [a, b, c]);
        assert_invariants(&ws);
    }

    /// Seleção mista: a fixada sai da seleção, o resto agrupa.
    #[test]
    fn group_tabs_filters_pinned_tabs_out_of_the_selection() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        let c = ws.append_tab("zsh", None);
        ws.pin_tab(a, 0);

        let group = ws.group_tabs(&[a, b], "g", GroupColor::Blue).unwrap();
        assert_invariants(&ws);
        assert_eq!(ws.group(group).unwrap().tabs(), [b]);
        assert_eq!(ws.pinned(), [a]);
        assert_eq!(order(&ws), [a, b, c]);
        assert_eq!(track(&ws), [b, c]);
    }

    /// Seleção só de fixadas se comporta como seleção vazia: `None`, sem
    /// consumir `GroupId`.
    #[test]
    fn group_tabs_with_only_pinned_tabs_is_an_empty_selection() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.append_tab("zsh", None);
        ws.pin_tab(a, 0);
        let before = ws.clone();
        assert_eq!(ws.group_tabs(&[a], "g", GroupColor::Blue), None);
        assert_eq!(ws, before);
    }

    /// Fixada ativa, fecha: foco na fixada **seguinte**.
    #[test]
    fn closing_the_active_pinned_tab_focuses_the_next_pinned() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..4).map(|_| ws.append_tab("zsh", None)).collect();
        let (p1, p2, p3, t) = (ids[0], ids[1], ids[2], ids[3]);
        ws.pin_tab(p1, 0);
        ws.pin_tab(p2, 1);
        ws.pin_tab(p3, 2);
        ws.activate_tab(p2);

        assert_eq!(ws.close_tab(p2), Some(p3));
        assert_eq!(ws.active_tab(), Some(p3));
        assert_eq!(ws.pinned(), [p1, p3]);
        assert_eq!(order(&ws), [p1, p3, t]);
        assert_invariants(&ws);
    }

    /// Sem seguinte, a **anterior**.
    #[test]
    fn closing_the_last_active_pinned_tab_focuses_the_previous_pinned() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..3).map(|_| ws.append_tab("zsh", None)).collect();
        let (p1, p2, t) = (ids[0], ids[1], ids[2]);
        ws.pin_tab(p1, 0);
        ws.pin_tab(p2, 1);
        ws.activate_tab(p2);

        assert_eq!(ws.close_tab(p2), Some(p1));
        assert_eq!(ws.pinned(), [p1]);
        assert_eq!(track(&ws), [t]);
        assert_invariants(&ws);
    }

    /// Sem outras fixadas, a primeira navegável da trilha.
    #[test]
    fn closing_the_only_pinned_tab_focuses_the_first_navigable_track_tab() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..4).map(|_| ws.append_tab("zsh", None)).collect();
        let (p, a, b, c) = (ids[0], ids[1], ids[2], ids[3]);
        let collapsed = ws.group_tabs(&[a], "col", GroupColor::Red).unwrap();
        ws.collapse_group(collapsed, true);
        ws.pin_tab(p, 0);
        ws.activate_tab(p);

        // `a` está em grupo colapsado e é pulado: a primeira navegável é `b`.
        assert_eq!(ws.close_tab(p), Some(b));
        assert_eq!(ws.active_tab(), Some(b));
        assert!(ws.pinned().is_empty());
        assert!(ws.group(collapsed).unwrap().is_collapsed());
        assert_eq!(order(&ws), [a, b, c]);
        assert_invariants(&ws);
    }

    /// Só grupo colapsado na trilha: o equivalente do `collapsed_fallback`
    /// (a aba dele, e ativá-la expande o grupo).
    #[test]
    fn closing_the_only_pinned_tab_falls_back_to_a_collapsed_group() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "col", GroupColor::Red).unwrap();
        ws.collapse_group(group, true);
        ws.pin_tab(p, 0);
        ws.activate_tab(p);

        assert_eq!(ws.close_tab(p), Some(a));
        assert!(!ws.group(group).unwrap().is_collapsed());
    }

    /// Fixada ativa, fecha, e não há mais nada: `None`.
    #[test]
    fn closing_the_last_tab_of_all_leaves_no_active_tab() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        ws.pin_tab(p, 0);
        assert_eq!(ws.close_tab(p), None);
        assert!(ws.pinned().is_empty());
        assert!(ws.groups().is_empty());
    }

    /// Fechar fixada que não é a ativa não mexe no foco.
    #[test]
    fn closing_an_inactive_pinned_tab_keeps_focus() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        ws.pin_tab(p, 0);
        ws.activate_tab(a);
        assert_eq!(ws.close_tab(p), Some(a));
        assert!(ws.pinned().is_empty());
    }

    /// Fecha a última aba da trilha com fixadas vivas: foco na **última**
    /// fixada, nunca `None` (é o que impediria a UI de fechar a janela).
    #[test]
    fn closing_the_last_track_tab_focuses_the_last_pinned() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..3).map(|_| ws.append_tab("zsh", None)).collect();
        let (p1, p2, t) = (ids[0], ids[1], ids[2]);
        ws.pin_tab(p1, 0);
        ws.pin_tab(p2, 1);
        ws.activate_tab(t);

        assert_eq!(ws.close_tab(t), Some(p2));
        assert_eq!(ws.active_tab(), Some(p2));
        assert!(ws.groups().is_empty());
        assert_eq!(ws.pinned(), [p1, p2]);
        assert_invariants(&ws);
    }

    /// Fecha a última aba **visível** da trilha com o resto em grupo
    /// colapsado: o `collapsed_fallback` vem antes da fixada.
    #[test]
    fn closing_a_track_tab_prefers_the_collapsed_fallback_over_a_pinned() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        let t = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "col", GroupColor::Red).unwrap();
        ws.pin_tab(p, 0);
        ws.collapse_group(group, true);
        ws.activate_tab(t);

        assert_eq!(ws.close_tab(t), Some(a));
    }

    /// Fechar aba da trilha com vizinha continua pela escada de sempre --
    /// a fixada só entra quando a escada não acha nada.
    #[test]
    fn closing_a_track_tab_with_a_neighbour_ignores_the_pinned_zone() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..3).map(|_| ws.append_tab("zsh", None)).collect();
        let (p, a, b) = (ids[0], ids[1], ids[2]);
        ws.pin_tab(p, 0);
        ws.activate_tab(b);

        assert_eq!(ws.close_tab(b), Some(a));
    }

    /// Colapsar o grupo da ativa sem mais nada na trilha cai na última
    /// fixada (a escada é compartilhada com `close_tab`).
    #[test]
    fn collapsing_the_only_track_group_focuses_the_last_pinned() {
        let mut ws = Workspace::new();
        let p1 = ws.append_tab("zsh", None);
        let p2 = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "g", GroupColor::Red).unwrap();
        ws.pin_tab(p1, 0);
        ws.pin_tab(p2, 1);
        ws.activate_tab(a);

        assert!(ws.collapse_group(group, true));
        assert_eq!(ws.active_tab(), Some(p2));
        assert!(ws.group(group).unwrap().is_collapsed());
    }

    /// Ativar fixada funciona: não há grupo a expandir nem MRU a atualizar.
    #[test]
    fn activating_a_pinned_tab_works_and_clears_indicators() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        ws.pin_tab(p, 0);
        ws.tab_mut(p).unwrap().mark_bell();
        assert_eq!(ws.active_tab(), Some(a));

        assert!(ws.activate_tab(p));
        assert_eq!(ws.active_tab(), Some(p));
        assert!(!ws.tab(p).unwrap().bell());
    }

    /// `navigable_order`: fixadas na frente, depois só as abas de grupo
    /// não colapsado; `tab_at_navigable_index` e `tab.next`/`tab.prev`
    /// seguem a mesma ordem.
    #[test]
    fn navigable_order_puts_pinned_first_and_skips_collapsed_groups() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..5).map(|_| ws.append_tab("zsh", None)).collect();
        let (p1, p2, a, b, c) = (ids[0], ids[1], ids[2], ids[3], ids[4]);
        let collapsed = ws.group_tabs(&[b], "col", GroupColor::Red).unwrap();
        ws.pin_tab(p1, 0);
        ws.pin_tab(p2, 1);
        ws.collapse_group(collapsed, true);

        assert_eq!(order(&ws), [p1, p2, a, b, c]);
        assert_eq!(track(&ws), [a, b, c]);
        assert_eq!(navigable(&ws), [p1, p2, a, c]);
        assert_eq!(ws.tab_at_navigable_index(0), Some(p1));
        assert_eq!(ws.tab_at_navigable_index(1), Some(p2));
        assert_eq!(ws.tab_at_navigable_index(2), Some(a));
        assert_eq!(ws.tab_at_navigable_index(3), Some(c));
        assert_eq!(ws.tab_at_navigable_index(4), None);
        assert_eq!(ws.activate_navigable_index(1), Some(p2));

        // `tab.next` anda da zona para a trilha e dá a volta pela zona.
        assert_eq!(ws.next_tab(), Some(a));
        assert_eq!(ws.next_tab(), Some(c));
        assert_eq!(ws.next_tab(), Some(p1));
        assert_eq!(ws.prev_tab(), Some(c));
        assert_invariants(&ws);
    }

    /// `group.next`/`group.prev` não envolvem fixadas: com a ativa fixada
    /// não há grupo de origem, e o gesto entra pela ponta (primeiro indo
    /// para frente, último indo para trás).
    #[test]
    fn group_navigation_from_a_pinned_tab_enters_from_the_edge() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "api", GroupColor::Red).unwrap();
        ws.group_tabs(&[b], "web", GroupColor::Blue).unwrap();
        ws.pin_tab(p, 0);

        let mut indo = ws.clone();
        indo.activate_tab(p);
        assert_eq!(indo.next_group(), Some(a));
        assert_eq!(indo.pinned(), [p]);

        let mut voltando = ws.clone();
        voltando.activate_tab(p);
        assert_eq!(voltando.prev_group(), Some(b));
    }

    /// `tab.new` com a ativa fixada vai para o **fim** da trilha, no
    /// último run implícito se a trilha terminar em um (ADR-0087 §6).
    #[test]
    fn append_tab_from_a_pinned_tab_joins_the_trailing_implicit_run() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        let b = ws.append_tab("zsh", None);
        ws.group_tabs(&[a], "g", GroupColor::Red).unwrap(); // [g:a] [b]
        ws.pin_tab(p, 0);
        ws.activate_tab(p);

        let n = ws.append_tab("zsh", None);
        assert_invariants(&ws);
        assert_eq!(ws.active_tab(), Some(n));
        assert_eq!(ws.pinned(), [p]);
        assert_eq!(track(&ws), [a, b, n]);
        assert_eq!(ws.groups().len(), 2);
        assert_eq!(ws.group_of_tab(n), ws.group_of_tab(b));
    }

    /// Trilha terminando em grupo explícito: run implícito novo no fim.
    #[test]
    fn append_tab_from_a_pinned_tab_opens_a_new_run_after_an_explicit_group() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        let a = ws.append_tab("zsh", None);
        let group = ws.group_tabs(&[a], "g", GroupColor::Red).unwrap();
        ws.pin_tab(p, 0);
        ws.activate_tab(p);

        let n = ws.append_tab("zsh", None);
        assert_invariants(&ws);
        assert_eq!(track(&ws), [a, n]);
        assert_eq!(ws.groups().len(), 2);
        assert_eq!(ws.groups()[0].id(), group);
        assert!(ws.groups()[1].is_implicit());
        assert_eq!(ws.pinned(), [p]);
    }

    /// Só fixadas e nenhuma trilha: `tab.new` cria o primeiro run.
    #[test]
    fn append_tab_from_a_pinned_tab_with_an_empty_track_creates_a_run() {
        let mut ws = Workspace::new();
        let p = ws.append_tab("zsh", None);
        ws.pin_tab(p, 0);
        assert!(ws.groups().is_empty());

        let n = ws.append_tab("zsh", None);
        assert_invariants(&ws);
        assert_eq!(order(&ws), [p, n]);
        assert_eq!(ws.groups().len(), 1);
    }

    /// A abertura das fixadas: entra na zona na posição dada e **não**
    /// ativa nada; nasce fora de todo grupo.
    #[test]
    fn insert_pinned_tab_with_panes_does_not_activate() {
        use crate::pane::PaneTree;

        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        assert_eq!(ws.active_tab(), Some(a));

        let p1 = ws.insert_pinned_tab_with_panes(PaneTree::new("zsh"), 0);
        let p2 = ws.insert_pinned_tab_with_panes(PaneTree::new("zsh"), 99);
        let p3 = ws.insert_pinned_tab_with_panes(PaneTree::new("zsh"), 1);
        assert_invariants(&ws);
        assert_eq!(ws.active_tab(), Some(a));
        assert_eq!(ws.pinned(), [p1, p3, p2]);
        assert_eq!(order(&ws), [p1, p3, p2, a]);
        assert_eq!(track(&ws), [a]);
        assert_eq!(ws.group_of_tab(p1), None);
        assert!(ws.tab(p3).is_some());
        // IDs seguem monotônicos: a próxima aba não reaproveita nenhum.
        let n = ws.append_tab("zsh", None);
        assert!(![p1, p2, p3, a].contains(&n));
    }

    /// A zona faz round-trip pelo JSON, e um JSON sem o campo (`pinned`
    /// ausente) carrega como zona vazia (`#[serde(default)]`).
    #[test]
    fn pinned_round_trips_and_defaults_to_empty() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", None);
        ws.append_tab("zsh", None);
        ws.pin_tab(a, 0);
        let json = serde_json::to_string(&ws).expect("serializa");
        let restored: Workspace = serde_json::from_str(&json).expect("deserializa");
        assert_eq!(ws, restored);

        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value.as_object_mut().unwrap().remove("pinned");
        let old: Workspace = serde_json::from_value(value).expect("campo ausente tem default");
        assert!(old.pinned().is_empty());
    }

    /// Uma sequência misturada de operações mantém o invariante de lugar
    /// único após cada passo.
    #[test]
    fn single_place_invariant_holds_after_mixed_operations() {
        let mut ws = Workspace::new();
        let ids: Vec<TabId> = (0..6).map(|_| ws.append_tab("zsh", None)).collect();
        assert_invariants(&ws);
        let group = ws
            .group_tabs(&[ids[1], ids[2]], "g", GroupColor::Red)
            .unwrap();
        assert_invariants(&ws);
        ws.pin_tab(ids[0], 0);
        assert_invariants(&ws);
        ws.pin_tab(ids[1], 1);
        assert_invariants(&ws);
        ws.move_pinned(ids[1], 0);
        assert_invariants(&ws);
        ws.unpin_tab(ids[0], UnpinTarget::IntoGroup { group, pos: 0 });
        assert_invariants(&ws);
        ws.pin_tab(ids[4], 1);
        assert_invariants(&ws);
        ws.unpin_tab(ids[1], UnpinTarget::NewRun { group_index: 0 });
        assert_invariants(&ws);
        ws.close_tab(ids[4]);
        assert_invariants(&ws);
        ws.close_tab(ids[3]);
        assert_invariants(&ws);
        ws.ungroup(group);
        assert_invariants(&ws);
    }

    // Invariante do ADR-0006: round-trip Workspace -> JSON -> Workspace
    // preserva IDs, ordem e metadados -- incluindo grupo explícito e
    // implícito misturados.
    #[test]
    fn round_trips_through_json() {
        let mut ws = Workspace::new();
        let a = ws.append_tab("zsh", Some(PathBuf::from("/home/user")));
        let b = ws.append_tab("bash", None);
        let c = ws.append_tab("fish", None);
        ws.tab_mut(a)
            .unwrap()
            .set_custom_title(Some("backend".to_string()));
        ws.tab_mut(b).unwrap().mark_activity();
        let group = ws.group_tabs(&[b], "api", GroupColor::Purple).unwrap();
        ws.rename_group(group, "backend-api");
        ws.collapse_group(group, true);
        ws.activate_tab(c);

        let json = serde_json::to_string(&ws).expect("serializa");
        let restored: Workspace = serde_json::from_str(&json).expect("deserializa");

        assert_eq!(ws, restored);
    }
}
