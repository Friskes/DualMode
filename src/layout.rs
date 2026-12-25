//! Снимок окон и расчёт, куда их вернуть после смены режима. Без Windows API, поэтому проверяется тестами.

use crate::geom::Rect;

/// Окно самой программы. В быстром режиме оно остаётся на виду: режим переключают и из него.
pub const WINDOW_EXE: &str = "dualmode-window.exe";

/// Режим двухрежимного монитора.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Обычный: точек больше, частота ниже.
    Desktop,
    /// Быстрый: точек меньше, частота выше.
    Game,
}

impl Mode {
    pub const ALL: [Self; 2] = [Self::Desktop, Self::Game];

    pub fn other(self) -> Self {
        match self {
            Self::Desktop => Self::Game,
            Self::Game => Self::Desktop,
        }
    }

    /// Имя режима в командах, в журнале и в памяти о мониторах.
    pub fn token(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Game => "game",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.token() == token)
    }
}

/// Что монитор умеет в одном режиме: родное разрешение и наибольшая частота, 0 - частота неизвестна.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub w: u32,
    pub h: u32,
    pub hz: u32,
}

impl Spec {
    /// Короткое имя разрешения: "4K", "1K".
    pub fn name(self) -> &'static str {
        const NAMES: [(u32, &str); 7] =
            [(7600, "8K"), (6000, "6K"), (5000, "5K"), (3800, "4K"), (3000, "3K"), (2500, "2K"), (1900, "1K")];
        NAMES.iter().find(|(w, _)| self.w >= *w).map_or("HD", |(_, name)| name)
    }
}

/// "4K 240".
impl std::fmt::Display for Spec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hz = if self.hz > 0 { format!(" {}", self.hz) } else { String::new() };
        write!(f, "{}{hz}", self.name())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Screen {
    /// Постоянное имя монитора: у двухрежимного одно на оба режима, хотя Windows видит два разных монитора.
    pub id: String,
    /// Двухрежимный, которым управляет программа.
    pub dual: bool,
    pub rect: Rect,
    pub dpi: u32,
    pub primary: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WinId {
    pub hwnd: isize,
    pub pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Normal,
    Max,
    Min,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Win {
    pub id: WinId,
    pub exe: String,
    pub show: Show,
    /// Свёрнутое окно при разворачивании займёт весь экран.
    pub to_max: bool,
    /// Место обычного (не развёрнутого) состояния.
    pub normal: Rect,
    /// Где окно на самом деле: у прижатого к краю экрана отличается от `normal`.
    pub rect: Rect,
    /// Место, каким его хранит Windows: у свёрнутого окна - без пересчёта в масштаб монитора.
    pub spot: Rect,
    /// Диалог или панель: отдельно от хозяина не сворачивается.
    pub owned: bool,
    /// Без рамки во весь монитор: картинка, видео.
    pub full: bool,
    pub screen: Option<usize>,
}

impl Win {
    fn is_ours(&self) -> bool {
        self.exe == WINDOW_EXE
    }
}

/// Окна сверху вниз и мониторы в момент снимка.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub screens: Vec<Screen>,
    pub wins: Vec<Win>,
    pub active: Option<WinId>,
}

impl Layout {
    /// Окна двухрежимного монитора, которые прячутся на время быстрого режима. Окна других сворачивать нельзя:
    /// свёрнутому окну Windows молча меняет экран, и после разворачивания программа рисует мыло в чужом масштабе.
    pub fn to_hide(&self) -> Vec<WinId> {
        let hides = |w: &&Win| self.on_dual(w) && w.show != Show::Min && !w.owned && !w.is_ours();
        self.wins.iter().filter(hides).map(|w| w.id).collect()
    }

    pub fn find(&self, id: WinId) -> Option<&Win> {
        self.wins.iter().find(|w| w.id == id)
    }

    fn screen(&self, w: &Win) -> Option<&Screen> {
        self.screens.get(w.screen?)
    }

    fn on_dual(&self, w: &Win) -> bool {
        self.screen(w).is_some_and(|s| s.dual)
    }
}

/// Цель для одного окна: монитор, место и состояние после переключения.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: WinId,
    pub exe: String,
    pub show: Show,
    pub to_max: bool,
    pub normal: Rect,
    pub rect: Rect,
    /// Где окно стояло перед сменой мониторов.
    pub was: Rect,
    pub owned: bool,
    pub full: bool,
    pub screen: Rect,
    /// Окно на двухрежимном мониторе.
    pub dual: bool,
    pub dpi: u32,
}

/// Номер монитора, на котором лежит большая часть окна; `rect` - место окна в масштабе этого монитора.
pub fn screen_of(screens: &[Screen], rect: impl Fn(&Screen) -> Rect) -> Option<usize> {
    let (i, area) = screens.iter().map(|s| s.rect.overlap(rect(s))).enumerate().max_by_key(|x| x.1)?;
    (area > 0).then_some(i)
}

/// То же место на мониторе с другим началом координат и масштабом.
fn remap(r: Rect, from: &Screen, to: &Screen) -> Rect {
    let k = |v: i32| (v as f64 * to.dpi as f64 / from.dpi as f64).round() as i32;
    Rect::xywh(to.rect.l + k(r.l - from.rect.l), to.rect.t + k(r.t - from.rect.t), k(r.w()), k(r.h()))
}

fn place(w: &Win, from: &Screen, to: &Screen, show: Show) -> Place {
    Place {
        id: w.id,
        exe: w.exe.clone(),
        show,
        to_max: w.to_max || w.show == Show::Max,
        normal: remap(w.normal, from, to),
        rect: remap(w.rect, from, to),
        was: w.spot,
        owned: w.owned,
        full: w.full,
        screen: to.rect,
        dual: to.dual,
        dpi: to.dpi,
    }
}

/// Куда вернуть окна, снизу вверх. Монитор берётся из `now` (снимок перед переключением), точное место на двухрежимном и
/// диалоги, скрытые с хозяином, - из `saved` (как было в этом режиме в прошлый раз), кроме окон, которые были спрятаны
/// в быстром: их место там Windows испортила. С `hide_dual` окна двухрежимного остаются свёрнутыми.
pub fn plan(now: &Layout, saved: Option<&Layout>, screens: &[Screen], hide_dual: bool) -> Vec<Place> {
    let mut out: Vec<((bool, bool, usize), Place)> = Vec::new();
    let target = |w: &Win, from: &Screen| {
        let hidden = |s: &Screen| s.dual && hide_dual && !w.is_ours();
        screens.iter().find(|s| s.id == from.id && !hidden(s))
    };
    for (z, w) in now.wins.iter().enumerate() {
        let old = saved.and_then(|l| {
            let (z, s) = l.wins.iter().enumerate().find(|(_, s)| s.id == w.id)?;
            Some((z, s, l.screen(s).filter(|at| at.dual)?))
        });
        let hidden = old.filter(|_| w.show == Show::Min).map(|o| o.2);
        let Some(from) = hidden.or_else(|| now.screen(w)) else { continue };
        let Some(to) = target(w, from) else { continue };
        let opened = old.is_some_and(|o| o.1.show == Show::Min) && w.show != Show::Min;
        let spoiled = opened && to.rect.w() < from.rect.w();
        out.push(match old.filter(|_| to.dual && !spoiled) {
            Some((oz, s, at)) => {
                let mut p = place(s, at, to, s.show);
                p.was = w.spot;
                if opened {
                    p.rect = p.normal;
                    p.show = if s.to_max { Show::Max } else { Show::Normal };
                }
                ((to.dual, opened, if opened { z } else { oz }), p)
            }
            None => ((to.dual, to.dual && saved.is_some(), z), place(w, from, to, w.show)),
        });
    }
    for (l, (z, w)) in saved.iter().flat_map(|l| l.wins.iter().enumerate().map(move |w| (l, w))) {
        if w.owned && now.find(w.id).is_none() {
            let Some(from) = l.screen(w) else { continue };
            let Some(to) = target(w, from) else { continue };
            out.push(((to.dual, false, z), place(w, from, to, w.show)));
        }
    }
    out.sort_by_key(|(k, _)| (k.0, k.1, usize::MAX - k.2));
    out.into_iter().map(|x| x.1).collect()
}

/// Окно, которое должно получить фокус: активное на другом мониторе и окно самой программы остаются активными, иначе
/// прежнее активное на двухрежимном. Активное спрятано - верхнее из видимых: клавиши не должны уходить в свёрнутое окно.
pub fn active(now: &Layout, saved: Option<&Layout>, places: &[Place]) -> Option<WinId> {
    let visible = |p: &&Place| p.show != Show::Min;
    let placed = |id: &WinId| places.iter().filter(visible).any(|p| p.id == *id);
    let aside = now.active.filter(|a| now.find(*a).is_some_and(|w| !now.on_dual(w) || w.is_ours()));
    let known = [aside, saved.and_then(|l| l.active), now.active].into_iter().flatten().find(placed);
    known.or_else(|| places.iter().rev().find(visible).map(|p| p.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dual(mode: Mode) -> Screen {
        let (w, h, dpi) = if mode == Mode::Desktop { (3840, 2160, 192) } else { (1920, 1080, 96) };
        Screen { id: "dual".into(), dual: true, rect: Rect::xywh(0, 0, w, h), dpi, primary: true }
    }

    fn side(mode: Mode) -> Screen {
        let (x, y) = if mode == Mode::Desktop { (3840, 367) } else { (1920, -185) };
        Screen { id: "side".into(), dual: false, rect: Rect::xywh(x, y, 2560, 1440), dpi: 120, primary: false }
    }

    fn screens(mode: Mode) -> Vec<Screen> {
        vec![dual(mode), side(mode)]
    }

    fn win(n: isize, show: Show, r: Rect, screens: &[Screen]) -> Win {
        Win {
            id: WinId { hwnd: n, pid: 7 },
            exe: format!("app{n}.exe"),
            show,
            to_max: false,
            normal: r,
            rect: r,
            spot: r,
            owned: false,
            full: false,
            screen: screen_of(screens, |_| r),
        }
    }

    fn layout(mode: Mode, wins: Vec<Win>) -> Layout {
        Layout { screens: screens(mode), wins, active: None }
    }

    #[test]
    fn spec_has_a_short_name() {
        let name = |w, h, hz| Spec { w, h, hz }.to_string();
        assert_eq!(name(3840, 2160, 240), "4K 240");
        assert_eq!(name(1920, 1080, 480), "1K 480");
        assert_eq!((name(5120, 2160, 165), name(2560, 1080, 330)), ("5K 165".into(), "2K 330".into()));
        assert_eq!((name(6016, 3384, 165), name(3008, 1692, 330)), ("6K 165".into(), "3K 330".into()));
        assert_eq!((name(1280, 720, 720), name(3840, 2160, 0)), ("HD 720".into(), "4K".into()));
    }

    #[test]
    fn side_window_follows_its_monitor() {
        let s = screens(Mode::Game);
        let now = layout(Mode::Game, vec![win(1, Show::Normal, Rect::xywh(2295, 2, 625, 375), &s)]);
        let p = plan(&now, None, &screens(Mode::Desktop), false);
        assert_eq!(p[0].rect, Rect::xywh(4215, 554, 625, 375));
        assert_eq!(p[0].show, Show::Normal);
    }

    #[test]
    fn dual_windows_stay_hidden_in_game() {
        let s = screens(Mode::Desktop);
        let now = layout(
            Mode::Desktop,
            vec![
                win(1, Show::Max, Rect::xywh(-13, -13, 3866, 2106), &s),
                win(2, Show::Normal, Rect::xywh(4000, 500, 800, 600), &s),
            ],
        );
        let p = plan(&now, None, &screens(Mode::Game), true);
        assert_eq!(p.iter().map(|p| p.id.hwnd).collect::<Vec<_>>(), [2]);
        assert_eq!(p[0].rect, Rect::xywh(2080, -52, 800, 600));
    }

    #[test]
    fn only_visible_dual_windows_are_hidden() {
        let s = screens(Mode::Desktop);
        let on_dual = Rect::xywh(100, 100, 800, 600);
        let mut dialog = win(4, Show::Normal, on_dual, &s);
        dialog.owned = true;
        let now = layout(
            Mode::Desktop,
            vec![
                win(1, Show::Normal, on_dual, &s),
                win(2, Show::Max, side(Mode::Desktop).rect, &s),
                win(3, Show::Min, on_dual, &s),
                dialog,
            ],
        );
        assert_eq!(now.to_hide().iter().map(|i| i.hwnd).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn return_to_desktop_is_exact() {
        let s4 = screens(Mode::Desktop);
        let place = Rect::xywh(601, 303, 1001, 603);
        let saved = layout(Mode::Desktop, vec![win(1, Show::Normal, place, &s4)]);
        let sf = screens(Mode::Game);
        let now = layout(Mode::Game, vec![win(1, Show::Min, Rect::xywh(300, 151, 1001, 603), &sf)]);
        let p = plan(&now, Some(&saved), &s4, false);
        assert_eq!((p[0].show, p[0].normal, p[0].rect), (Show::Normal, place, place));
    }

    #[test]
    fn window_opened_in_game_is_scaled_to_desktop() {
        let sf = screens(Mode::Game);
        let now = layout(Mode::Game, vec![win(1, Show::Normal, Rect::xywh(300, 150, 500, 300), &sf)]);
        let saved = layout(Mode::Desktop, vec![]);
        let p = plan(&now, Some(&saved), &screens(Mode::Desktop), false);
        assert_eq!(p[0].rect, Rect::xywh(600, 300, 1000, 600));
    }

    #[test]
    fn window_moved_to_other_monitor_in_game_stays_there() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let saved = layout(
            Mode::Desktop,
            vec![
                win(1, Show::Normal, Rect::xywh(100, 100, 900, 700), &s4),
                win(2, Show::Normal, Rect::xywh(4000, 500, 800, 600), &s4),
            ],
        );
        let now = layout(
            Mode::Game,
            vec![
                win(1, Show::Normal, Rect::xywh(2000, 0, 900, 700), &sf),
                win(2, Show::Normal, Rect::xywh(50, 60, 400, 300), &sf),
            ],
        );
        let p = plan(&now, Some(&saved), &s4, false);
        let at = |n: isize| p.iter().find(|p| p.id.hwnd == n).expect("окно в плане").rect;
        assert_eq!(at(1), Rect::xywh(3920, 552, 900, 700));
        assert_eq!(at(2), Rect::xywh(100, 120, 800, 600));
    }

    #[test]
    fn window_opened_from_taskbar_in_game_stays_open() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let r4 = Rect::xywh(200, 200, 1200, 800);
        let mut min = win(1, Show::Min, r4, &s4);
        min.to_max = true;
        let saved = layout(Mode::Desktop, vec![min, win(2, Show::Min, r4, &s4)]);
        let open = Rect::xywh(100, 100, 600, 400);
        let now = layout(Mode::Game, vec![win(1, Show::Max, open, &sf), win(2, Show::Normal, open, &sf)]);
        let p = plan(&now, Some(&saved), &s4, false);
        let get = |n: isize| p.iter().find(|p| p.id.hwnd == n).expect("окно в плане");
        assert_eq!(get(1).show, Show::Max);
        assert_eq!((get(2).show, get(2).rect), (Show::Normal, r4));
    }

    #[test]
    fn order_is_bottom_to_top_with_new_windows_above() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let r = Rect::xywh(200, 200, 800, 600);
        let saved = layout(Mode::Desktop, vec![win(1, Show::Normal, r, &s4), win(2, Show::Normal, r, &s4)]);
        let now = layout(Mode::Game, vec![win(9, Show::Normal, r, &sf), win(2, Show::Min, r, &sf), win(1, Show::Min, r, &sf)]);
        let p = plan(&now, Some(&saved), &s4, false);
        assert_eq!(p.iter().map(|p| p.id.hwnd).collect::<Vec<_>>(), [2, 1, 9]);
    }

    #[test]
    fn hidden_window_returns_even_if_windows_put_it_elsewhere() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let place = Rect::xywh(0, 0, 3840, 2160);
        let saved = layout(Mode::Desktop, vec![win(1, Show::Normal, place, &s4)]);
        let now = layout(Mode::Game, vec![win(1, Show::Min, Rect::xywh(2000, 0, 900, 700), &sf)]);
        let p = plan(&now, Some(&saved), &s4, false);
        assert_eq!((p[0].dual, p[0].show, p[0].rect), (true, Show::Normal, place));
    }

    #[test]
    fn window_hidden_in_last_game_takes_its_place_from_desktop() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let now = layout(
            Mode::Desktop,
            vec![
                win(1, Show::Normal, Rect::xywh(1500, 300, 1600, 1200), &s4),
                win(2, Show::Normal, Rect::xywh(200, 200, 800, 600), &s4),
            ],
        );
        let bad = Rect::xywh(332, 0, 800, 506);
        let saved = layout(Mode::Game, vec![win(2, Show::Min, bad, &sf), win(1, Show::Min, bad, &sf)]);
        let p = plan(&now, Some(&saved), &sf, false);
        assert_eq!(p.iter().map(|p| p.id.hwnd).collect::<Vec<_>>(), [2, 1]);
        assert_eq!((p[1].show, p[1].rect), (Show::Normal, Rect::xywh(750, 150, 800, 600)));
    }

    #[test]
    fn big_minimized_window_belongs_to_the_dual() {
        let stored = Rect::xywh(0, 0, 3840, 2160);
        assert_eq!(screen_of(&screens(Mode::Game), |s| stored.resized(192, s.dpi)), Some(0));
    }

    #[test]
    fn panel_hidden_with_its_owner_returns_to_its_place() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let on_side = Rect::xywh(4500, 600, 700, 500);
        let mut panel = win(2, Show::Normal, on_side, &s4);
        panel.owned = true;
        let r = Rect::xywh(200, 200, 800, 600);
        let saved = layout(Mode::Desktop, vec![panel, win(1, Show::Normal, r, &s4)]);
        let now = layout(Mode::Game, vec![win(1, Show::Min, r, &sf)]);
        let p = plan(&now, Some(&saved), &s4, false);
        let panel = p.iter().find(|p| p.id.hwnd == 2).expect("панель в плане");
        assert_eq!((panel.rect, panel.dual), (on_side, false));
    }

    #[test]
    fn window_outside_monitors_is_left_alone() {
        let s = screens(Mode::Game);
        let now = layout(Mode::Game, vec![win(1, Show::Min, Rect::xywh(-2230, -102, 375, 813), &s)]);
        assert!(plan(&now, None, &screens(Mode::Desktop), false).is_empty());
    }

    #[test]
    fn focus_returns_to_window_used_before_game() {
        let s4 = screens(Mode::Desktop);
        let sf = screens(Mode::Game);
        let r = Rect::xywh(200, 200, 800, 600);
        let mut saved = layout(Mode::Desktop, vec![win(1, Show::Normal, r, &s4)]);
        saved.active = Some(WinId { hwnd: 1, pid: 7 });
        let side = Rect::xywh(2000, 0, 500, 500);
        let mut now = layout(Mode::Game, vec![win(2, Show::Normal, side, &sf), win(1, Show::Min, r, &sf)]);
        let p = plan(&now, Some(&saved), &s4, false);
        assert_eq!(active(&now, Some(&saved), &p), saved.active);
        now.active = Some(WinId { hwnd: 2, pid: 7 });
        assert_eq!(active(&now, Some(&saved), &p), now.active);
    }

    #[test]
    fn hidden_active_window_gives_focus_to_top_visible_one() {
        let s4 = screens(Mode::Desktop);
        let side = Rect::xywh(4000, 500, 500, 500);
        let mut now = layout(
            Mode::Desktop,
            vec![
                win(1, Show::Max, dual(Mode::Desktop).rect, &s4),
                win(2, Show::Normal, side, &s4),
                win(3, Show::Normal, side, &s4),
            ],
        );
        now.active = Some(WinId { hwnd: 1, pid: 7 });
        let p = plan(&now, None, &screens(Mode::Game), true);
        assert_eq!(active(&now, None, &p), Some(WinId { hwnd: 2, pid: 7 }));
    }

    #[test]
    fn own_window_stays_in_sight() {
        let s4 = screens(Mode::Desktop);
        let mut ours = win(1, Show::Normal, Rect::xywh(1060, 480, 1720, 1200), &s4);
        ours.exe = WINDOW_EXE.into();
        let id = ours.id;
        let mut now = layout(Mode::Desktop, vec![ours, win(2, Show::Normal, Rect::xywh(200, 200, 800, 600), &s4)]);
        now.active = Some(id);
        assert_eq!(now.to_hide().iter().map(|i| i.hwnd).collect::<Vec<_>>(), [2]);
        let p = plan(&now, None, &screens(Mode::Game), true);
        assert_eq!(p.iter().map(|p| (p.id, p.rect)).collect::<Vec<_>>(), [(id, Rect::xywh(530, 240, 860, 600))]);
        assert_eq!(active(&now, None, &p), Some(id));
    }
}
