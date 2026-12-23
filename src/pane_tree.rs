//! 가운데 영역의 칸 트리. 워크스페이스마다 하나 두고 화면·gpui 없이 순수 함수로만 다룬다.
//!
//! 칸(`Pane`)은 자기 탭 줄의 탭 id와 보이는 탭을 갖고, 분할(`Split`)은 같은 방향으로 늘어선 자식과
//! 그 몫(합 1)을 갖는다. 탭 순서(`tab_order`)는 칸을 읽는 순서(왼→오, 위→아래)로 이은 것이라
//! 사이드바·⌘1~9·다음/이전 탭·`tab list`가 모두 이 순서를 따른다.

use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};

/// 칸 하나가 분할 안에서 가질 수 있는 가장 작은 몫.
pub const MIN_SHARE: f32 = 0.1;
/// 에이전트가 옆 칸을 만들려고 메인 칸을 처음 자를 때 메인 칸에 남기는 몫.
pub const MAIN_SHARE: f32 = 0.6;
/// 에이전트가 자를 때 어느 칸도 이보다 작게 만들지 않는다(넓이, 높이).
pub const MIN_PANE: (f32, f32) = (440., 280.);
/// 칸 사이 손잡이(분할선) 두께.
pub const GAP: f32 = 6.;

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub id: usize,
    pub tabs: Vec<usize>,
    /// 이 칸에 보이는 탭.
    pub active: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Pane(Pane),
    Split {
        id: usize,
        /// 위아래로 늘어서는지. 아니면 좌우.
        down: bool,
        children: Vec<Node>,
        sizes: Vec<f32>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub root: Node,
    /// 키보드가 있는 칸.
    pub focused: usize,
    next: usize,
    /// The sub-workspace of each tab, by its place in the sidebar. Empty without sub-workspaces. A closed
    /// tab stays here until the next pass (`set_groups`), so a pane can go on within its group.
    groups: HashMap<usize, usize>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            root: Node::Pane(Pane {
                id: 0,
                tabs: Vec::new(),
                active: None,
            }),
            focused: 0,
            next: 1,
            groups: HashMap::new(),
        }
    }
}

/// 창 좌표의 사각형(논리 픽셀).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
}

/// 분할 안 두 자식 사이의 손잡이. 끌면 `index`와 `index + 1` 두 자식의 몫만 바뀐다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    pub split: usize,
    pub index: usize,
    pub down: bool,
    pub rect: Rect,
    /// `index` 자식이 시작하는 자리(분할 방향 좌표).
    pub start: f32,
    /// 분할 안 손잡이를 뺀 길이. 몫은 이 길이에 곱한다.
    pub avail: f32,
}

/// 끌어 놓을 가장자리. `first`면 왼쪽·위.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub down: bool,
    pub first: bool,
}

/// 칸 크기에 따른 칸 수 상한. 에이전트가 여는 것만 이 상한을 지킨다.
pub fn pane_cap(w: f32, h: f32) -> usize {
    if w >= 2400. || (w >= 1800. && h >= 1100.) {
        4
    } else if w >= 1600. {
        3
    } else {
        2
    }
}

fn leaves<'a>(node: &'a Node, out: &mut Vec<&'a Pane>) {
    match node {
        Node::Pane(pane) => out.push(pane),
        Node::Split { children, .. } => children.iter().for_each(|c| leaves(c, out)),
    }
}

fn find_pane(node: &mut Node, id: usize) -> Option<&mut Pane> {
    match node {
        Node::Pane(pane) => (pane.id == id).then_some(pane),
        Node::Split { children, .. } => children.iter_mut().find_map(|c| find_pane(c, id)),
    }
}

fn normalize(sizes: &mut [f32]) {
    let sum: f32 = sizes.iter().sum();
    if sum > 0. && sum.is_finite() {
        sizes.iter_mut().for_each(|s| *s /= sum);
    } else {
        let n = sizes.len().max(1) as f32;
        sizes.iter_mut().for_each(|s| *s = 1. / n);
    }
}

/// 빈 칸을 없애고, 자식 하나 남은 분할을 접고, 같은 방향 분할 안 분할은 형제로 녹인다(몫은 곱해 유지).
fn prune_node(node: Node) -> Option<Node> {
    match node {
        Node::Pane(pane) => (!pane.tabs.is_empty()).then_some(Node::Pane(pane)),
        Node::Split {
            id,
            down,
            children,
            sizes,
        } => {
            let mut kept = Vec::new();
            let mut shares = Vec::new();
            for (child, share) in children.into_iter().zip(sizes) {
                match prune_node(child) {
                    Some(Node::Split {
                        down: inner,
                        children,
                        sizes,
                        ..
                    }) if inner == down => {
                        shares.extend(sizes.iter().map(|s| s * share));
                        kept.extend(children);
                    }
                    Some(child) => {
                        kept.push(child);
                        shares.push(share);
                    }
                    None => {}
                }
            }
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ => {
                    normalize(&mut shares);
                    Some(Node::Split {
                        id,
                        down,
                        children: kept,
                        sizes: shares,
                    })
                }
            }
        }
    }
}

/// `target` 칸 옆에 `new`를 둔다. `sibling`이면 부모가 같은 방향일 때 형제로 끼우고 몫을 고르게 하며,
/// 아니면 늘 그 칸 자리에 `keep` 몫으로 중첩한다(주변 칸 크기가 바뀌지 않는다).
fn insert_beside(
    node: &mut Node,
    target: usize,
    down: bool,
    new: &mut Option<Node>,
    before: bool,
    sibling: bool,
    keep: f32,
    next: &mut usize,
) {
    if new.is_none() {
        return;
    }
    if let Node::Pane(pane) = node {
        if pane.id == target {
            let old = std::mem::replace(node, Node::Pane(Pane { id: usize::MAX, tabs: vec![], active: None }));
            let added = new.take().unwrap();
            let (children, sizes) = if before {
                (vec![added, old], vec![1. - keep, keep])
            } else {
                (vec![old, added], vec![keep, 1. - keep])
            };
            *next += 1;
            *node = Node::Split {
                id: *next - 1,
                down,
                children,
                sizes,
            };
        }
        return;
    }
    let Node::Split {
        down: here,
        children,
        sizes,
        ..
    } = node
    else {
        return;
    };
    if sibling && *here == down {
        let at = children
            .iter()
            .position(|c| matches!(c, Node::Pane(p) if p.id == target));
        if let Some(at) = at {
            let at = if before { at } else { at + 1 };
            children.insert(at, new.take().unwrap());
            let n = children.len();
            *sizes = vec![1. / n as f32; n];
            return;
        }
    }
    for child in children.iter_mut() {
        insert_beside(child, target, down, new, before, sibling, keep, next);
    }
}

fn place(node: &Node, r: Rect, panes: &mut Vec<(usize, Rect)>, dividers: &mut Vec<Divider>) {
    match node {
        Node::Pane(pane) => panes.push((pane.id, r)),
        Node::Split {
            id,
            down,
            children,
            sizes,
        } => {
            let n = children.len();
            let (origin, along) = if *down { (r.y, r.h) } else { (r.x, r.w) };
            let avail = (along - GAP * (n as f32 - 1.)).max(0.);
            let mut at = origin;
            let mut used = 0.;
            for (i, child) in children.iter().enumerate() {
                // 정수 픽셀: 자식마다 반올림하고 마지막 자식이 나머지를 갖는다(소수 픽셀 터미널은 흐려진다).
                let size = if i + 1 == n {
                    avail - used
                } else {
                    (avail * sizes[i]).round()
                };
                used += size;
                let rect = if *down {
                    Rect { y: at, h: size, ..r }
                } else {
                    Rect { x: at, w: size, ..r }
                };
                place(child, rect, panes, dividers);
                if i + 1 < n {
                    let gap = if *down {
                        Rect { y: at + size, h: GAP, ..r }
                    } else {
                        Rect { x: at + size, w: GAP, ..r }
                    };
                    dividers.push(Divider {
                        split: *id,
                        index: i,
                        down: *down,
                        rect: gap,
                        start: at,
                        avail,
                    });
                }
                at += size + GAP;
            }
        }
    }
}

impl Layout {
    fn new_id(&mut self) -> usize {
        self.next += 1;
        self.next - 1
    }

    /// 칸들, 읽는 순서(왼→오, 위→아래).
    pub fn panes(&self) -> Vec<&Pane> {
        let mut out = Vec::new();
        leaves(&self.root, &mut out);
        out
    }

    pub fn pane(&self, id: usize) -> Option<&Pane> {
        self.panes().into_iter().find(|p| p.id == id)
    }

    fn pane_mut(&mut self, id: usize) -> Option<&mut Pane> {
        find_pane(&mut self.root, id)
    }

    pub fn count(&self) -> usize {
        self.panes().len()
    }

    pub fn tab_order(&self) -> Vec<usize> {
        self.panes()
            .iter()
            .flat_map(|p| p.tabs.iter().copied())
            .collect()
    }

    pub fn pane_of(&self, tab: usize) -> Option<usize> {
        self.panes()
            .iter()
            .find(|p| p.tabs.contains(&tab))
            .map(|p| p.id)
    }

    /// 칸마다 보이는 탭.
    pub fn shown(&self) -> Vec<usize> {
        self.panes().iter().filter_map(|p| p.active).collect()
    }

    /// Whether some pane shows `tab`: `shown().contains(&tab)` without building the list.
    pub fn shows(&self, tab: usize) -> bool {
        fn walk(node: &Node, tab: usize) -> bool {
            match node {
                Node::Pane(pane) => pane.active == Some(tab),
                Node::Split { children, .. } => children.iter().any(|c| walk(c, tab)),
            }
        }
        walk(&self.root, tab)
    }

    pub fn focused_tab(&self) -> Option<usize> {
        self.pane(self.focused).and_then(|p| p.active)
    }

    /// Takes a tab out of its pane. If the pane showed it, the pane shows the next tab, else the one before,
    /// and one of the same group first. An empty pane stays.
    fn take_tab(&mut self, tab: usize) -> Option<usize> {
        let id = self.pane_of(tab)?;
        let groups = std::mem::take(&mut self.groups);
        if let Some(pane) = self.pane_mut(id)
            && let Some(at) = pane.tabs.iter().position(|&t| t == tab)
        {
            pane.tabs.remove(at);
            if pane.active == Some(tab) {
                let next = pane.tabs.get(at).copied();
                let before = at.checked_sub(1).and_then(|i| pane.tabs.get(i)).copied();
                let is_mate = |t: &usize| groups.get(t) == groups.get(&tab);
                pane.active = next.filter(is_mate).or(before.filter(is_mate)).or(next).or(before);
            }
        }
        self.groups = groups;
        Some(id)
    }

    /// Notes which group each open tab is in and forgets closed tabs. Call it after `reconcile`, which still
    /// needs the group of a tab that just closed.
    pub fn set_groups(&mut self, groups: HashMap<usize, usize>) {
        self.groups = groups;
    }

    /// Shows a tab in its pane without moving the keyboard there.
    pub fn show(&mut self, tab: usize) {
        if let Some(pane) = self.pane_of(tab).and_then(|id| self.pane_mut(id)) {
            pane.active = Some(tab);
        }
    }

    /// 빈 칸·자식 하나 분할·같은 방향 중첩을 정리한다. 모든 칸이 비면 빈 칸 하나를 남긴다.
    fn prune(&mut self) {
        // 포커스 칸이 비어 사라지면 앞 칸(없으면 다음 칸)으로 옮긴다.
        let panes = self.panes();
        if let Some(at) = panes.iter().position(|p| p.id == self.focused)
            && panes[at].tabs.is_empty()
        {
            let alive = |p: &&&Pane| !p.tabs.is_empty();
            let target = panes[..at]
                .iter()
                .rev()
                .find(alive)
                .or_else(|| panes[at + 1..].iter().find(alive))
                .map(|p| p.id);
            if let Some(target) = target {
                self.focused = target;
            }
        }
        let root = std::mem::replace(&mut self.root, Node::Pane(Pane { id: 0, tabs: vec![], active: None }));
        self.root = prune_node(root).unwrap_or(Node::Pane(Pane {
            id: self.focused,
            tabs: Vec::new(),
            active: None,
        }));
        if self.pane(self.focused).is_none() {
            self.focused = self.panes()[0].id;
        }
    }

    /// removeTab: 칸이 비면 칸이 사라지고 포커스는 앞 칸(없으면 다음 칸)으로 간다.
    pub fn remove_tab(&mut self, tab: usize) {
        if self.take_tab(tab).is_some() {
            self.prune();
        }
    }

    /// 그 탭을 그 칸에 보이고 그 칸에 포커스를 둔다.
    pub fn activate(&mut self, tab: usize) -> bool {
        let Some(id) = self.pane_of(tab) else {
            return false;
        };
        if let Some(pane) = self.pane_mut(id) {
            pane.active = Some(tab);
        }
        self.focused = id;
        true
    }

    /// addTab: 그 칸 탭 줄 오른쪽 끝에. `background`면 목록에만 넣는다(칸이 비었으면 보인다).
    pub fn add_tab(&mut self, pane: usize, tab: usize, background: bool) {
        self.take_tab(tab);
        if let Some(p) = self.pane_mut(pane) {
            p.tabs.push(tab);
            if !background || p.active.is_none() {
                p.active = Some(tab);
            }
        }
        self.prune();
    }

    /// splitPane: `target` 칸 옆에 `tab`만 든 새 칸을 만들고 포커스를 준다. 탭이 다른 칸에 있었으면 옮긴다.
    /// 부모가 같은 방향이면 형제로 끼우고 고르게 나누며, 아니면 반으로 나눈다.
    /// 그 칸에 그 탭 하나뿐이면 나눌 것이 없어 그대로 둔다.
    pub fn split_pane(&mut self, target: usize, down: bool, tab: usize, before: bool) -> Option<usize> {
        let alone = self.pane(target)?.tabs == [tab];
        if alone {
            self.activate(tab);
            return Some(target);
        }
        self.take_tab(tab);
        let id = self.new_id();
        let mut new = Some(Node::Pane(Pane {
            id,
            tabs: vec![tab],
            active: Some(tab),
        }));
        insert_beside(&mut self.root, target, down, &mut new, before, true, 0.5, &mut self.next);
        self.focused = id;
        self.prune();
        Some(id)
    }

    /// splitOff: 에이전트용. 늘 그 칸 자리에 중첩해 주변 칸 크기를 바꾸지 않고 포커스도 옮기지 않는다.
    /// `keep`은 `target` 칸에 남는 몫.
    pub fn split_off(&mut self, target: usize, down: bool, tab: usize, keep: f32) -> Option<usize> {
        if self.pane(target)?.tabs == [tab] {
            return Some(target);
        }
        self.take_tab(tab);
        let id = self.new_id();
        let mut new = Some(Node::Pane(Pane {
            id,
            tabs: vec![tab],
            active: Some(tab),
        }));
        insert_beside(&mut self.root, target, down, &mut new, false, false, keep, &mut self.next);
        self.prune();
        Some(id)
    }

    /// moveTab: 탭을 그 칸 `index` 자리(없으면 끝)에 옮겨 보이고 그 칸에 포커스를 둔다.
    pub fn move_tab(&mut self, tab: usize, pane: usize, index: Option<usize>) {
        if self.pane(pane).is_none() {
            return;
        }
        self.take_tab(tab);
        if let Some(p) = self.pane_mut(pane) {
            let at = index.unwrap_or(p.tabs.len()).min(p.tabs.len());
            p.tabs.insert(at, tab);
            p.active = Some(tab);
        }
        self.focused = pane;
        self.prune();
    }

    /// dropTab: 가운데면 그 칸으로 옮기고, 가장자리면 그쪽에 나눈다(왼쪽·위는 앞에).
    pub fn drop_tab(&mut self, tab: usize, pane: usize, edge: Option<Edge>) {
        match edge {
            None => self.move_tab(tab, pane, None),
            Some(e) => {
                self.split_pane(pane, e.down, tab, e.first);
            }
        }
    }

    /// 손잡이 양옆 두 자식의 몫만 바꾼다. 둘의 합은 그대로, 둘 다 `MIN_SHARE` 이상.
    pub fn resize(&mut self, split: usize, index: usize, share: f32) {
        fn walk(node: &mut Node, split: usize, index: usize, share: f32) {
            if let Node::Split {
                id,
                children,
                sizes,
                ..
            } = node
            {
                if *id == split && index + 1 < sizes.len() {
                    let pair = sizes[index] + sizes[index + 1];
                    if pair >= 2. * MIN_SHARE {
                        let a = share.clamp(MIN_SHARE, pair - MIN_SHARE);
                        sizes[index] = a;
                        sizes[index + 1] = pair - a;
                    }
                    return;
                }
                children
                    .iter_mut()
                    .for_each(|c| walk(c, split, index, share));
            }
        }
        walk(&mut self.root, split, index, share);
    }

    /// 손잡이를 포인터 자리(분할 방향 좌표)로 끈다. 포인터가 손잡이 가운데에 오게 한다.
    pub fn drag_divider(&mut self, d: &Divider, pointer: f32) {
        if d.avail > 0. {
            self.resize(d.split, d.index, (pointer - GAP / 2. - d.start) / d.avail);
        }
    }

    /// 손잡이 양옆 두 자식을 반반으로.
    pub fn even_divider(&mut self, d: &Divider) {
        fn pair(node: &Node, split: usize, index: usize) -> Option<f32> {
            match node {
                Node::Split {
                    id,
                    children,
                    sizes,
                    ..
                } => {
                    if *id == split {
                        return Some(sizes.get(index)? + sizes.get(index + 1)?);
                    }
                    children.iter().find_map(|c| pair(c, split, index))
                }
                Node::Pane(_) => None,
            }
        }
        if let Some(sum) = pair(&self.root, d.split, d.index) {
            self.resize(d.split, d.index, sum / 2.);
        }
    }

    /// mergeAll(분할 닫기): 모든 칸의 탭을 읽는 순서대로 한 줄에, 포커스 칸의 보이던 탭을 맨 앞에. 탭은 닫지 않는다.
    pub fn merge_all(&mut self) {
        let first = self.focused_tab();
        let mut tabs: Vec<usize> = first.into_iter().collect();
        tabs.extend(self.tab_order().into_iter().filter(|&t| Some(t) != first));
        let active = tabs.first().copied();
        self.root = Node::Pane(Pane {
            id: self.focused,
            tabs,
            active,
        });
    }

    /// 읽는 순서로 `step`칸 옮긴 칸(돌아간다).
    pub fn step_pane(&self, step: isize) -> Option<usize> {
        let panes = self.panes();
        let at = panes.iter().position(|p| p.id == self.focused)? as isize;
        let n = panes.len() as isize;
        Some(panes[(at + step).rem_euclid(n) as usize].id)
    }

    /// reconcile: 워크스페이스 탭 목록(`order`)에 맞춘다. 없어진 탭은 칸에서 빼고, 새 탭은 포커스 칸에서
    /// `order`의 바로 앞 탭 뒤에(없으면 끝) 목록으로만 넣고, 칸마다 탭 줄 순서를 `order`에 맞춘다.
    /// `active`가 있으면 그 탭을 보이고 그 칸에 포커스를 둔다.
    pub fn reconcile(&mut self, order: &[usize], active: Option<usize>) {
        let alive: HashSet<usize> = order.iter().copied().collect();
        for tab in self.tab_order() {
            if !alive.contains(&tab) {
                self.remove_tab(tab);
            }
        }
        let mut known: HashSet<usize> = self.tab_order().into_iter().collect();
        let focused = self.focused;
        for (i, &tab) in order.iter().enumerate() {
            if !known.insert(tab) {
                continue;
            }
            if let Some(pane) = self.pane_mut(focused) {
                let at = order[..i]
                    .iter()
                    .rev()
                    .find_map(|t| pane.tabs.iter().position(|x| x == t))
                    .map_or(pane.tabs.len(), |p| p + 1);
                pane.tabs.insert(at, tab);
                pane.active.get_or_insert(tab);
            }
        }
        let rank: HashMap<usize, usize> = order.iter().enumerate().map(|(i, &t)| (t, i)).collect();
        fn sort(node: &mut Node, rank: &HashMap<usize, usize>) {
            match node {
                Node::Pane(p) => p.tabs.sort_by_key(|t| rank.get(t).copied()),
                Node::Split { children, .. } => children.iter_mut().for_each(|c| sort(c, rank)),
            }
        }
        sort(&mut self.root, &rank);
        if let Some(tab) = active {
            self.activate(tab);
        }
        self.prune();
    }

    /// Whether `reconcile(order, None)` would change nothing: the same tabs in the same order, no empty
    /// pane to prune and focus on a pane that exists. The per-frame sync asks this to skip the work.
    pub fn settled(&self, order: &[usize]) -> bool {
        let panes = self.panes();
        panes.iter().flat_map(|p| &p.tabs).eq(order)
            && (panes.len() == 1 || panes.iter().all(|p| !p.tabs.is_empty()))
            && panes.iter().any(|p| p.id == self.focused)
    }

    /// placeAt(사이드바에서 끌어 놓기): `order`에서 놓은 자리 이웃 탭과 같은 칸에 둔다.
    /// 두 칸 경계에 놓으면 원래 칸이 이긴다.
    pub fn place_at(&mut self, tab: usize, order: &[usize]) {
        let Some(i) = order.iter().position(|&t| t == tab) else {
            return;
        };
        let prev = i.checked_sub(1).and_then(|j| self.pane_of(order[j]));
        let next = order.get(i + 1).and_then(|&t| self.pane_of(t));
        let own = self.pane_of(tab);
        let target = match (prev, next) {
            (Some(a), Some(b)) if a == b => a,
            (Some(a), Some(b)) => match own {
                Some(o) if o == a || o == b => o,
                _ => a,
            },
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return,
        };
        if Some(target) != own {
            self.add_tab(target, tab, true);
        }
    }

    /// 칸·손잡이 자리. `area`는 정수 픽셀로 준다.
    pub fn geometry(&self, area: Rect) -> (Vec<(usize, Rect)>, Vec<Divider>) {
        let (mut panes, mut dividers) = (Vec::new(), Vec::new());
        place(&self.root, area, &mut panes, &mut dividers);
        (panes, dividers)
    }

    /// arrange: 에이전트가 여는 탭의 자리. `quiet`이면 안 봐도 되는 것(목록에만), 아니면 봐야 하는 것(aside).
    /// `main`은 에이전트 터미널이 있는 칸과 키보드가 있는 칸이다: 보이는 탭을 바꾸지 않고 포커스도 뺏지 않는다.
    /// 화면에 보이게 놓았으면 true, 목록에만 넣었으면 false(listed).
    pub fn arrange(&mut self, tab: usize, quiet: bool, main: &[usize], area: Rect) -> bool {
        let (rects, _) = self.geometry(area);
        let main: Vec<usize> = main
            .iter()
            .copied()
            .filter(|m| rects.iter().any(|(id, _)| id == m))
            .collect();
        let mut others: Vec<(usize, Rect)> = rects
            .iter()
            .copied()
            .filter(|(id, _)| !main.contains(id))
            .collect();
        others.sort_by(|a, b| (b.1.w * b.1.h).total_cmp(&(a.1.w * a.1.h)));
        let home = main.first().copied().unwrap_or(self.focused);
        if quiet {
            let pane = others.first().map_or(home, |o| o.0);
            if self.pane_of(tab) != Some(pane) {
                self.add_tab(pane, tab, true);
            }
            return false;
        }
        // 이미 옆 칸에 보이면 그대로 둔다.
        if let Some(p) = self.pane_of(tab)
            && !main.contains(&p)
            && self.pane(p).is_some_and(|p| p.active == Some(tab))
        {
            return true;
        }
        let room = rects.len() < pane_cap(area.w, area.h);
        if let Some(&(side, r)) = others.first() {
            match cut(r, 0.5).filter(|_| room) {
                Some(down) => {
                    self.split_off(side, down, tab, 0.5);
                }
                None => self.add_tab(side, tab, false),
            }
            return true;
        }
        let r = rects.iter().find(|(id, _)| *id == home).map(|x| x.1);
        // 칸이 하나뿐이면 최소 크기보다 작아도 옆 칸 하나는 만든다(좁은 창에서도 에이전트가 보여 줄 자리).
        let lone = rects.len() == 1;
        match r
            .and_then(|r| cut(r, MAIN_SHARE).or_else(|| lone.then_some(r.h > r.w)))
            .filter(|_| room)
        {
            Some(down) => {
                self.split_off(home, down, tab, MAIN_SHARE);
                true
            }
            None => {
                self.add_tab(home, tab, true);
                false
            }
        }
    }

    /// showBeside: 서브 에이전트 기록·팀원 탭을 리더 옆에 보인다. 이미 화면에 있으면 거기로,
    /// 리더의 다른 팀원이 칸을 갖고 있으면 그 칸 아래에 쌓고, 아니면 리더 칸 오른쪽에.
    pub fn show_beside(&mut self, tab: usize, leader: Option<usize>, mates: &[usize]) {
        if self.shown().contains(&tab) {
            self.activate(tab);
            return;
        }
        let leader_pane = leader.and_then(|l| self.pane_of(l));
        let mate = self
            .panes()
            .iter()
            .find(|p| {
                Some(p.id) != leader_pane
                    && p.active.is_some_and(|a| a != tab && mates.contains(&a))
            })
            .map(|p| p.id);
        let placed = match (mate, leader_pane) {
            (Some(m), _) => self.split_pane(m, true, tab, false),
            (None, Some(l)) => self.split_pane(l, false, tab, false),
            (None, None) => None,
        };
        if placed.is_none() {
            self.activate(tab);
        }
    }

    /// 세션 파일에 적을 모양. 탭은 `index`가 돌려주는 워크스페이스 안 자리로 적는다.
    pub fn to_json(&self, index: impl Fn(usize) -> Option<usize>) -> Value {
        fn node(n: &Node, index: &dyn Fn(usize) -> Option<usize>) -> Value {
            match n {
                Node::Pane(p) => json!({
                    "tabs": p.tabs.iter().filter_map(|&t| index(t)).collect::<Vec<_>>(),
                    "active": p.active.and_then(index),
                }),
                Node::Split {
                    down,
                    children,
                    sizes,
                    ..
                } => json!({
                    "down": down,
                    "sizes": sizes,
                    "children": children.iter().map(|c| node(c, index)).collect::<Vec<_>>(),
                }),
            }
        }
        let focused = self.panes().iter().position(|p| p.id == self.focused);
        json!({ "root": node(&self.root, &index), "focused": focused })
    }

    /// `to_json`으로 적은 것을 읽는다. `id`는 워크스페이스 안 자리를 지금 탭 id로 바꾼다(없어진 탭은 None).
    pub fn from_json(value: &Value, id: impl Fn(usize) -> Option<usize>) -> Option<Self> {
        fn node(v: &Value, id: &dyn Fn(usize) -> Option<usize>, next: &mut usize) -> Option<Node> {
            *next += 1;
            let me = *next - 1;
            if let Some(children) = v["children"].as_array() {
                let children: Vec<Node> = children
                    .iter()
                    .filter_map(|c| node(c, id, next))
                    .collect();
                let mut sizes: Vec<f32> = v["sizes"]
                    .as_array()
                    .map(|s| s.iter().map(|x| x.as_f64().unwrap_or(0.) as f32).collect())
                    .unwrap_or_default();
                if sizes.len() != children.len() || sizes.iter().any(|s| *s < MIN_SHARE / 2.) {
                    sizes = vec![1.; children.len()];
                }
                normalize(&mut sizes);
                return Some(Node::Split {
                    id: me,
                    down: v["down"].as_bool().unwrap_or(false),
                    children,
                    sizes,
                });
            }
            let tab = |x: &Value| x.as_u64().and_then(|i| id(i as usize));
            let tabs: Vec<usize> = v["tabs"].as_array()?.iter().filter_map(tab).collect();
            let active = tab(&v["active"])
                .filter(|a| tabs.contains(a))
                .or(tabs.first().copied());
            Some(Node::Pane(Pane { id: me, tabs, active }))
        }
        let mut next = 0;
        let root = node(&value["root"], &id, &mut next)?;
        let mut layout = Self {
            root,
            focused: 0,
            next,
            groups: HashMap::new(),
        };
        let panes = layout.panes();
        let at = value["focused"].as_u64().unwrap_or(0) as usize;
        layout.focused = panes.get(at).or(panes.first()).map_or(0, |p| p.id);
        layout.prune();
        Some(layout)
    }

    /// 예전 두 칸 저장 형식에서 옮긴다.
    pub fn two_panes(
        first: Vec<usize>,
        second: Vec<usize>,
        shown: [usize; 2],
        active: usize,
        down: bool,
        ratio: f32,
    ) -> Self {
        let pane = |id, tabs: Vec<usize>, shown: usize| {
            let active = tabs.contains(&shown).then_some(shown).or(tabs.first().copied());
            Node::Pane(Pane { id, tabs, active })
        };
        let ratio = ratio.clamp(MIN_SHARE, 1. - MIN_SHARE);
        let mut layout = Self {
            root: Node::Split {
                id: 2,
                down,
                children: vec![pane(0, first, shown[0]), pane(1, second, shown[1])],
                sizes: vec![ratio, 1. - ratio],
            },
            focused: active.min(1),
            next: 3,
            groups: HashMap::new(),
        };
        layout.prune();
        layout
    }
}

/// 칸 `r`을 잘라 `keep` 몫을 남길 수 있는 방향. 좌우가 먼저, 안 맞을 때만 위아래.
fn cut(r: Rect, keep: f32) -> Option<bool> {
    let fits = |len: f32, min: f32| {
        let avail = len - GAP;
        avail * keep >= min && avail * (1. - keep) >= min
    };
    if fits(r.w, MIN_PANE.0) && r.h >= MIN_PANE.1 {
        Some(false)
    } else if fits(r.h, MIN_PANE.1) && r.w >= MIN_PANE.0 {
        Some(true)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 탭 1..=n을 든 칸 하나.
    fn one(n: usize) -> Layout {
        let mut l = Layout::default();
        let order: Vec<usize> = (1..=n).collect();
        l.reconcile(&order, Some(1));
        l
    }

    fn area(w: f32, h: f32) -> Rect {
        Rect { x: 0., y: 0., w, h }
    }

    #[test]
    fn reconcile_adds_new_tabs_to_focused_pane_after_previous() {
        let mut l = one(3);
        assert_eq!(l.tab_order(), vec![1, 2, 3]);
        let right = l.split_pane(l.focused, false, 3, false).unwrap();
        assert_eq!(l.focused, right);
        // 오른쪽 칸에 포커스가 있을 때 새 탭은 오른쪽 칸 끝에 들어가고 목록으로만 들어간다.
        l.reconcile(&[1, 2, 3, 4], None);
        assert_eq!(l.pane(right).unwrap().tabs, vec![3, 4]);
        assert_eq!(l.pane(right).unwrap().active, Some(3));
        // 보는 탭으로 주면 그 칸에 보인다.
        l.reconcile(&[1, 2, 3, 4], Some(4));
        assert_eq!(l.focused_tab(), Some(4));
        // 없어진 탭은 빠진다.
        l.reconcile(&[1, 3, 4], None);
        assert_eq!(l.tab_order(), vec![1, 3, 4]);
    }

    #[test]
    fn settled_means_reconcile_changes_nothing() {
        let mut l = one(4);
        l.split_pane(l.focused, false, 3, false).unwrap();
        l.split_pane(l.focused, true, 4, false).unwrap();
        let order = l.tab_order();
        assert!(l.settled(&order));
        let before = l.clone();
        l.reconcile(&order, None);
        assert_eq!(l, before);
        // A new tab, a closed tab and a new order all need the full pass.
        assert!(!l.settled(&[1, 2, 3, 4, 5]));
        assert!(!l.settled(&[1, 2, 3]));
        assert!(!l.settled(&[2, 1, 3, 4]));
        assert!(Layout::default().settled(&[]));
    }

    #[test]
    fn a_pane_goes_on_within_the_group_of_the_tab_it_loses() {
        let mut l = one(4);
        l.set_groups([(1, 0), (2, 1), (3, 1), (4, 2)].into());
        l.activate(3);
        l.reconcile(&[1, 2, 4], None);
        assert_eq!(l.focused_tab(), Some(2), "the one before is in the same group, the next one is not");
        l.reconcile(&[1, 4], None);
        assert_eq!(l.focused_tab(), Some(4), "none is left, so the next tab");
    }

    #[test]
    fn remove_tab_shows_next_then_previous_and_drops_empty_pane() {
        let mut l = one(4);
        l.activate(2);
        l.remove_tab(2);
        assert_eq!(l.focused_tab(), Some(3));
        l.remove_tab(4);
        l.activate(3);
        l.remove_tab(3);
        assert_eq!(l.focused_tab(), Some(1));
        // 칸이 비면 칸이 사라지고 포커스는 앞 칸으로.
        let mut l = one(3);
        let mid = l.split_pane(l.focused, false, 2, false).unwrap();
        let last = l.split_pane(mid, false, 3, false).unwrap();
        assert_eq!(l.count(), 3);
        l.remove_tab(3);
        assert_eq!((l.count(), l.focused), (2, mid));
        l.remove_tab(1);
        assert_eq!((l.count(), l.focused_tab()), (1, Some(2)));
        assert!(l.pane(last).is_none());
    }

    #[test]
    fn split_same_direction_becomes_even_siblings() {
        let mut l = one(3);
        let first = l.focused;
        let b = l.split_pane(first, false, 2, false).unwrap();
        l.split_pane(b, false, 3, false).unwrap();
        let Node::Split { children, sizes, down, .. } = &l.root else {
            panic!("나뉘지 않았다");
        };
        assert!(!down);
        assert_eq!(children.len(), 3);
        assert!(sizes.iter().all(|s| (s - 1. / 3.).abs() < 1e-5));
        // 다른 방향이면 그 칸만 반으로 나눈다.
        let mut l = one(3);
        let b = l.split_pane(l.focused, false, 2, false).unwrap();
        l.split_pane(b, true, 3, true).unwrap();
        assert_eq!(l.tab_order(), vec![1, 3, 2]);
        // 그 칸에 탭 하나뿐이면 나누지 않는다.
        let before = l.clone();
        l.split_pane(b, true, 2, false);
        assert_eq!(l.root, before.root);
    }

    #[test]
    fn split_off_keeps_neighbours_and_focus() {
        let mut l = one(3);
        let a = l.focused;
        let b = l.split_pane(a, false, 2, false).unwrap();
        l.activate(1);
        l.resize(match &l.root { Node::Split { id, .. } => *id, _ => 0 }, 0, 0.7);
        l.split_off(b, false, 3, 0.5).unwrap();
        let Node::Split { sizes, children, .. } = &l.root else { panic!() };
        // 녹아든 형제의 몫은 곱해서 유지: 0.7은 그대로, 0.3이 0.15·0.15로.
        assert_eq!(children.len(), 3);
        assert!((sizes[0] - 0.7).abs() < 1e-5 && (sizes[1] - 0.15).abs() < 1e-5);
        assert_eq!(l.focused, a);
        assert_eq!(l.focused_tab(), Some(1));
    }

    #[test]
    fn prune_collapses_and_flattens() {
        // 같은 방향 분할 안 분할은 형제로 녹는다.
        let n = |id, t: usize| Node::Pane(Pane { id, tabs: vec![t], active: Some(t) });
        let mut l = Layout {
            root: Node::Split {
                id: 10,
                down: false,
                children: vec![
                    n(0, 1),
                    Node::Split { id: 11, down: false, children: vec![n(1, 2), n(2, 3)], sizes: vec![0.5, 0.5] },
                ],
                sizes: vec![0.6, 0.4],
            },
            focused: 0,
            next: 20,
            groups: HashMap::new(),
        };
        l.prune();
        let Node::Split { sizes, .. } = &l.root else { panic!() };
        assert_eq!(sizes.len(), 3);
        assert!((sizes[2] - 0.2).abs() < 1e-5);
        // 모두 비면 빈 칸 하나.
        for t in [1, 2, 3] {
            l.remove_tab(t);
        }
        assert_eq!(l.count(), 1);
        assert!(l.tab_order().is_empty());
    }

    #[test]
    fn move_drop_merge_and_step() {
        let mut l = one(4);
        let a = l.focused;
        let b = l.split_pane(a, false, 4, false).unwrap();
        l.move_tab(2, b, Some(0));
        assert_eq!(l.tab_order(), vec![1, 3, 2, 4]);
        assert_eq!((l.focused, l.focused_tab()), (b, Some(2)));
        l.drop_tab(3, b, Some(Edge { down: true, first: true }));
        assert_eq!(l.count(), 3);
        assert_eq!(l.focused_tab(), Some(3));
        assert_eq!(l.step_pane(1), Some(b));
        assert_eq!(l.step_pane(-1), Some(a));
        // 분할 닫기: 포커스 칸의 보이던 탭이 앞에, 나머지는 읽는 순서로.
        l.merge_all();
        assert_eq!(l.count(), 1);
        assert_eq!(l.tab_order(), vec![3, 1, 2, 4]);
        assert_eq!(l.focused_tab(), Some(3));
    }

    #[test]
    fn resize_keeps_pair_and_min_share() {
        let mut l = one(3);
        let b = l.split_pane(l.focused, false, 2, false).unwrap();
        l.split_pane(b, false, 3, false);
        let id = match &l.root { Node::Split { id, .. } => *id, _ => 0 };
        l.resize(id, 0, 0.01);
        let Node::Split { sizes, .. } = &l.root else { panic!() };
        assert!((sizes[0] - MIN_SHARE).abs() < 1e-5);
        assert!((sizes[0] + sizes[1] - 2. / 3.).abs() < 1e-5);
        assert!((sizes[2] - 1. / 3.).abs() < 1e-5);
    }

    #[test]
    fn geometry_is_whole_pixels_and_last_takes_rest() {
        let mut l = one(3);
        let b = l.split_pane(l.focused, false, 2, false).unwrap();
        l.split_pane(b, false, 3, false);
        let (panes, dividers) = l.geometry(area(1001., 500.));
        assert_eq!(panes.len(), 3);
        assert!(panes.iter().all(|(_, r)| r.x.fract() == 0. && r.w.fract() == 0.));
        assert_eq!(panes[2].1.right(), 1001.);
        assert_eq!(dividers.len(), 2);
        assert_eq!(dividers[0].rect.x, panes[0].1.right());
        // 손잡이를 끌면 포인터가 손잡이 가운데에 온다.
        let d = dividers[0];
        l.drag_divider(&d, 400.);
        let (panes, dividers) = l.geometry(area(1001., 500.));
        assert!((dividers[0].rect.x + GAP / 2. - 400.).abs() <= 1.);
        assert_eq!(panes[2].1.right(), 1001.);
    }

    #[test]
    fn place_at_follows_neighbours_and_keeps_own_pane_on_border() {
        let mut l = one(4);
        let a = l.focused;
        let b = l.split_pane(a, false, 3, false).unwrap();
        l.move_tab(4, b, None);
        // 1 2 | 3 4. 탭 1을 3과 4 사이로 끌면 오른쪽 칸에 든다.
        l.place_at(1, &[2, 3, 1, 4]);
        assert_eq!(l.pane_of(1), Some(b));
        // 경계(2와 3 사이)에 놓으면 원래 칸 그대로.
        l.place_at(1, &[2, 1, 3, 4]);
        assert_eq!(l.pane_of(1), Some(b));
        l.reconcile(&[2, 1, 3, 4], None);
        assert_eq!(l.tab_order(), vec![2, 1, 3, 4]);
    }

    #[test]
    fn arrange_protects_main_pane_and_lists_when_tight() {
        // 좁은 창이라도 칸이 하나뿐이면 옆 칸 하나는 만든다(포커스·보이는 탭 그대로).
        let mut l = one(2);
        let main = l.focused;
        assert!(l.arrange(2, false, &[main], area(800., 500.)));
        assert_eq!(l.count(), 2);
        assert_eq!((l.focused, l.focused_tab()), (main, Some(1)));
        // 이미 둘로 나뉜 좁은 창에서는 더 자르지 않고 옆 칸 앞 탭으로.
        l.reconcile(&[1, 2, 3], None);
        assert!(l.arrange(3, false, &[main], area(800., 500.)));
        assert_eq!(l.count(), 2);
        // 넓으면 메인 칸을 한 번 잘라 60%를 남기고 좌우로 옆 칸을 만든다(포커스·보이는 탭 그대로).
        let mut l = one(3);
        let main = l.focused;
        assert!(l.arrange(2, false, &[main], area(1400., 800.)));
        let Node::Split { sizes, down, .. } = &l.root else { panic!() };
        assert!(!down && (sizes[0] - MAIN_SHARE).abs() < 1e-5);
        assert_eq!((l.focused, l.focused_tab()), (main, Some(1)));
        // 다음 것은 메인을 건드리지 않고 옆 칸 앞 탭으로(칸 수 상한 2).
        assert!(l.arrange(3, false, &[main], area(1400., 800.)));
        assert_eq!(l.count(), 2);
        assert_eq!(l.shown(), vec![1, 3]);
        assert!(l.shows(1) && l.shows(3) && !l.shows(2));
        // 안 봐도 되는 것은 옆 칸 목록에만.
        l.reconcile(&[1, 2, 3, 4], None);
        assert!(!l.arrange(4, true, &[main], area(1400., 800.)));
        assert_eq!(l.shown(), vec![1, 3]);
        assert_ne!(l.pane_of(4), Some(main));
        // 넓은 창이면 옆 칸을 반으로 더 나눈다.
        let mut l = one(3);
        let main = l.focused;
        l.arrange(2, false, &[main], area(2000., 1200.));
        l.arrange(3, false, &[main], area(2000., 1200.));
        assert_eq!(l.count(), 3);
        assert_eq!(l.focused_tab(), Some(1));
    }

    #[test]
    fn cap_grows_with_area() {
        assert_eq!(pane_cap(1500., 900.), 2);
        assert_eq!(pane_cap(1700., 900.), 3);
        assert_eq!(pane_cap(1800., 1100.), 4);
        assert_eq!(pane_cap(2400., 600.), 4);
        // 440×280보다 작게 자르지 않는다.
        assert_eq!(cut(area(880., 600.), 0.5), Some(true));
        assert_eq!(cut(area(900., 600.), 0.5), Some(false));
        assert_eq!(cut(area(600., 700.), 0.5), Some(true));
        assert_eq!(cut(area(600., 500.), 0.5), None);
    }

    #[test]
    fn show_beside_stacks_mates_under_each_other() {
        let mut l = one(4);
        let leader = l.focused;
        l.show_beside(2, Some(1), &[2, 3]);
        let first = l.pane_of(2).unwrap();
        assert_ne!(first, leader);
        l.show_beside(3, Some(1), &[2, 3]);
        let Node::Split { children, down, .. } = &l.root else { panic!() };
        assert!(!down);
        assert!(matches!(&children[1], Node::Split { down: true, .. }));
        // 이미 보이면 거기로 간다.
        let count = l.count();
        l.show_beside(2, Some(1), &[2, 3]);
        assert_eq!((l.count(), l.focused_tab()), (count, Some(2)));
    }

    #[test]
    fn json_round_trip_and_old_two_pane_format() {
        let mut l = one(3);
        let b = l.split_pane(l.focused, true, 3, false).unwrap();
        l.activate(1);
        let v = l.to_json(Some);
        let back = Layout::from_json(&v, |i| Some(i + 10)).unwrap();
        assert_eq!(back.tab_order(), vec![11, 12, 13]);
        assert_eq!(back.focused_tab(), Some(11));
        assert!(matches!(back.root, Node::Split { down: true, .. }));
        let _ = b;
        // 없어진 탭은 빠지고 빈 칸은 사라진다.
        let gone = Layout::from_json(&v, |i| (i != 3).then_some(i)).unwrap();
        assert_eq!(gone.count(), 1);
        let old = Layout::two_panes(vec![1, 2], vec![3], [2, 3], 1, false, 0.3);
        assert_eq!(old.tab_order(), vec![1, 2, 3]);
        assert_eq!((old.shown(), old.focused_tab()), (vec![2, 3], Some(3)));
    }
}
