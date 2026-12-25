//! Сценарии: что бывает с окнами и мониторами и что после этого должно быть на экране.

use crate::desk::*;
use crate::engine::Job;
use crate::layout::Mode;
use crate::{ddc, known};
use windows::world::{ASUS, Dual, Event, KTC, LG, PLAIN, Rect, State, TOOL, TOPMOST, Win, World, ms, world};

pub const ALL: [(&str, fn()); 55] = [
    ("usual", || typical(ASUS).round_trip(&view())),
    ("twice", twice),
    ("slow_programs", || slow_programs(700)),
    ("quick_programs", || slow_programs(200)),
    ("late_program", late_program),
    ("lg", || typical(LG).round_trip(&view())),
    ("ktc", || typical(KTC).round_trip(&view())),
    ("first_meeting", first_meeting),
    ("first_button", first_button),
    ("only_button", only_button),
    ("one_monitor", one_monitor),
    ("one_monitor_button", one_monitor_button),
    ("not_main", not_main),
    ("not_main_button", not_main_button),
    ("custom_resolution", custom_resolution),
    ("ordinary_monitor", ordinary_monitor),
    ("plugged_later", plugged_later),
    ("big_windows", big_windows),
    ("full_screen", full_screen),
    ("no_f11", no_f11),
    ("owned", owned),
    ("own_window", own_window),
    ("empty_owner", empty_owner),
    ("windows_stay", windows_stay),
    ("to_max_mark", to_max_mark),
    ("opened_in_fast", opened_in_fast),
    ("hides_in_tray", hides_in_tray),
    ("double_300", || double(300)),
    ("double_1500", || double(1500)),
    ("double_3500", || double(3500)),
    ("double_5200", || double(5200)),
    ("game_again_1500", || game_again(1500)),
    ("game_again_4000", || game_again(4000)),
    ("game_focus_3000", || game_focus(3000)),
    ("game_focus_5000", || game_focus(5000)),
    ("new_window", new_window),
    ("button", by_button),
    ("button_3000", || button_after(3000)),
    ("button_5000", || button_after(5000)),
    ("button_6500", || button_after(6500)),
    ("sleep_2500", || asleep(2500)),
    ("sleep_6000", || asleep(6000)),
    ("sleep_in_fast", sleep_in_fast),
    ("sleep_locked", sleep_locked),
    ("side_off", side_off),
    ("side_lost", side_lost),
    ("game_resolution", game_resolution),
    ("deaf", deaf),
    ("cleaning", cleaning),
    ("late_monitor", late_monitor),
    ("wrong_resolution", wrong_resolution),
    ("hung", hung),
    ("drag", drag),
    ("exit", exit),
    ("restart", restart),
];

/// Соседние окна прежние, а окна двухрежимного на виду, в том же порядке и уменьшены вместе с масштабом.
fn mapped(what: &str, before: &View, after: &View, k: f64) {
    rows(what, before, after, Row::on_side);
    let (was, is) = (&before.order, &after.order);
    check(&format!("{what}: order\n      was {was:?}\n      is  {is:?}"), was == is);
    let small = |v: i32| (f64::from(v) * k).round() as i32;
    for x in before.rows.iter().filter(|r| !r.on_side() && r.state == State::Normal) {
        let y = after.row(x.hwnd);
        let want = Rect::xywh(small(x.rect.l), small(x.rect.t), small(x.rect.w()), small(x.rect.h()));
        check(&format!("{what}: {} is at {:?}", x.exe, y.rect), !y.on_side() && y.state == x.state && y.rect.near(want));
    }
}

fn twice() {
    let s = typical(ASUS);
    let v = view();
    s.round_trip(&v);
    s.round_trip(&v);
    check("animation is back", world().animation == 1);
}

fn slow_programs(latency: u64) {
    let s = typical(ASUS);
    world().wins.iter_mut().for_each(|w| w.latency = latency);
    s.round_trip(&view());
}

/// Программа узнаёт о пропаже монитора, когда он уже вернулся, и двигает окно дважды: наше место должно быть третьим.
fn late_program() {
    let s = typical(ASUS);
    let v = view();
    for lag in [1500, 2000] {
        world().get(VOICE).lag = lag;
        let old = world().get(VOICE).placed;
        s.toggle(DONE);
        hidden("fast", &v, &view());
        s.toggle(DONE);
        same("desktop", &v, &view());
        let placed = world().get(VOICE).placed - old;
        check(&format!("the voice window was placed {placed} times in two switches"), placed <= 2);
    }
}

/// Монитора нет ни в памяти, ни в реестре: о втором режиме он говорит сам.
fn first_meeting() {
    let mut w = World::new(ASUS, Vec::new());
    w.registry.clear();
    let s = start(w, Vec::new(), true);
    let v = view();
    s.round_trip(&v);
    s.round_trip(&v);
    let e = known::about("AUS PG27UCWM 5&2");
    check(&format!("both modes are remembered: {e:?}"), e.seen.len() == 2 && e.control == Some(ddc::Control::Asus));
}

/// О втором режиме программа узнаёт, когда его включили кнопкой, и окна возвращает уже в этот раз. Пока монитора нет,
/// одно окно всплывает наверх само, как бывает и в жизни.
fn first_button() {
    let mut w = World::new(PLAIN, Vec::new());
    w.registry.clear();
    let _s = start(w, Vec::new(), true);
    let v = view();
    button(true, 2000);
    act("the chat pops up", |w| w.raise(CHAT));
    wait(11_000);
    mapped("fast", &v, &view(), 0.5);
    button(false, 13_000);
    same("desktop", &v, &view());
    check("both modes are remembered", known::about("ABC DUAL 27 5&2").seen.len() == 2);
}

/// Монитор без команд: щелчок ничего не делает, окна не трогает.
fn only_button() {
    let mut w = World::new(PLAIN, Vec::new());
    w.dual.faces[1].model = "ABC2701";
    w.registry[1].0 = "ABC2701".into();
    let s = start(w, Vec::new(), true);
    let v = view();
    s.toggle(3000);
    same("refused", &v, &view());
    check("nothing was minimized", world().wins.iter().all(|w| w.minimized == 0));
    button(true, 13_000);
    mapped("fast", &v, &view(), 0.5);
    button(false, 13_000);
    same("desktop", &v, &view());
}

fn alone(dual: Dual) -> Sim {
    let mut w = World::new(dual, Vec::new());
    w.side = false;
    start(w, Vec::new(), true)
}

fn one_monitor() {
    let s = alone(ASUS);
    let v = view();
    s.round_trip(&v);
    s.round_trip(&v);
}

fn one_monitor_button() {
    let _s = alone(PLAIN);
    let v = view();
    button(true, 13_000);
    mapped("fast", &v, &view(), 0.5);
    button(false, 13_000);
    same("desktop", &v, &view());
}

fn aside(dual: Dual) -> Sim {
    let mut w = World::new(dual, Vec::new());
    w.main = false;
    start(w, Vec::new(), true)
}

fn not_main() {
    aside(ASUS).round_trip(&view());
}

fn not_main_button() {
    let _s = aside(ASUS);
    let v = view();
    button(true, 13_000);
    mapped("fast", &v, &view(), 0.5);
    button(false, 13_000);
    same("desktop", &v, &view());
}

/// В обычном режиме пользователь поставил не родное разрешение: ждать родного не надо.
fn custom_resolution() {
    let mut w = World::new(ASUS, Vec::new());
    w.custom = Some((2560, 1440));
    let s = start(w, Vec::new(), true);
    let v = view();
    s.toggle(DONE);
    s.toggle(6500);
    check("windows are back without waiting", all_open());
    wait(5000);
    same("desktop", &v, &view());
}

/// О втором режиме ничего не известно: сон монитора программу не касается, а после него кнопка работает как в первый раз.
fn ordinary_monitor() {
    let mut w = World::new(PLAIN, Vec::new());
    w.registry.clear();
    let _s = start(w, Vec::new(), true);
    act("the monitor sleeps", |w| {
        w.after(0, Event::DualGone);
        w.after(4000, Event::DualBack);
    });
    wait(9000);
    act("the user moves the browser back", |w| w.move_by_hand(BROWSER, Rect::xywh(601, 303, 1801, 1203)));
    wait(2000);
    let v = view();
    button(true, 13_000);
    let small = Rect::xywh(301, 152, 901, 602);
    check("the browser is in its place", view().row(BROWSER).rect.near(small));
    button(false, 13_000);
    same("desktop", &v, &view());
}

/// Монитор включили уже при работающей программе, раньше она его не видела.
fn plugged_later() {
    let mut w = World::new(ASUS, Vec::new());
    w.registry.clear();
    w.dual_on = false;
    let s = start(w, Vec::new(), true);
    act("the monitor is turned on", |w| w.after(0, Event::DualBack));
    wait(20_000);
    act("a window is opened on it", |w| w.open_new(Win::new(CODE, "code.exe", Rect::xywh(300, 200, 1800, 1200), 192)));
    wait(1500);
    s.round_trip(&view());
}

fn big_windows() {
    let big = Win::new(0x71, "big.exe", Rect::xywh(1920, 100, 1900, 1900), 192);
    let tall = Win::new(0x72, "tall.exe", Rect::xywh(2600, 20, 1200, 2000), 192);
    start(World::new(ASUS, Vec::new()), vec![big, tall], true).round_trip(&view());
}

/// Плеер во весь двухрежимный монитор и картинка во весь соседний.
fn full_screen() {
    let player = Win::new(0x73, "player.exe", WHOLE, 192).full(WHOLE);
    let photos = Win::new(0x74, "photos.exe", SIDE, 120).full(SIDE);
    let s = start(World::new(ASUS, Vec::new()), vec![player, photos], true);
    let v = view();
    s.toggle(DONE);
    hidden("fast", &v, &view());
    s.toggle(12_500);
    same("desktop", &v, &view());
}

/// Программа, которую F11 в полный экран не возвращает: остальные окна и фокус от этого не страдают.
fn no_f11() {
    let stubborn = Win::new(0x73, "no_f11.exe", SIDE, 120).full(SIDE);
    let s = start(World::new(ASUS, Vec::new()), vec![stubborn], true);
    let v = view();
    s.toggle(12_500);
    s.toggle(12_500);
    let w = view();
    rows("desktop", &v, &w, |r| r.exe != "no_f11.exe");
    check("focus is the same", v.front == w.front);
}

/// Панель на соседнем мониторе, её хозяин на двухрежимном; диалог, плавающий виджет и окно поверх всех.
fn owned() {
    let mut panel = Win::new(0x75, "panel.exe", Rect::xywh(4500, 600, 700, 500), 120);
    let mut dialog = Win::new(0x76, "dialog.exe", Rect::xywh(2600, 1200, 900, 700), 192);
    let mut widget = Win::new(0x77, "widget.exe", Rect::xywh(5900, 500, 300, 200), 120);
    let mut top = Win::new(0x78, "top.exe", Rect::xywh(4100, 900, 500, 400), 120);
    (panel.owner, dialog.owner) = (CODE, CODE);
    widget.ex |= TOOL;
    top.ex |= TOPMOST;
    let s = start(World::new(ASUS, Vec::new()), vec![top, widget, panel, dialog], true);
    let v = view();
    s.toggle(DONE);
    rows("fast", &v, &view(), |r| r.on_side() && r.exe != "panel.exe");
    s.toggle(DONE);
    same("desktop", &v, &view());
}

/// Окно самой программы: щелчок в нём не должен его прятать.
fn own_window() {
    const OURS: isize = 0x90;
    let ours = Win::new(OURS, "dualmode-window.exe", Rect::xywh(1060, 480, 1720, 1200), 192);
    let s = start(World::new(ASUS, Vec::new()), vec![ours], true);
    world().activate(OURS);
    wait(900);
    let v = view();
    for _ in 0..2 {
        s.toggle(DONE);
        let f = view();
        rows("fast", &v, &f, Row::on_side);
        let place = f.row(OURS).rect;
        check(&format!("the own window is in its place: {place:?}"), place.near(Rect::xywh(530, 240, 860, 600)));
        check("the own window has the focus", world().front == OURS);
        check("other windows are hidden", ![BROWSER, CODE, CHAT].into_iter().any(is_open));
        s.toggle(DONE);
        same("desktop", &v, &view());
    }
}

/// Старые программы на Delphi: видимое окно 0x0 владеет формой.
fn empty_owner() {
    let mut app = Win::new(0x50, "app.exe", Rect::xywh(1920, 1080, 0, 0), 192);
    let mut form = Win::new(0x51, "form.exe", Rect::xywh(4300, 700, 800, 600), 120);
    (app.pid, form.pid, form.owner) = (9000, 9001, 0x50);
    start(World::new(ASUS, Vec::new()), vec![form, app], true).round_trip(&view());
}

/// Окна двухрежимного монитора не прятать.
fn windows_stay() {
    let s = start(World::new(ASUS, Vec::new()), Vec::new(), false);
    let v = view();
    for _ in 0..2 {
        s.toggle(DONE);
        mapped("fast", &v, &view(), 0.5);
        s.toggle(DONE);
        same("desktop", &v, &view());
    }
}

/// Окно развернули, свернула программа, потом его восстановили кнопкой: пометка "развернуть" у него остаётся.
fn to_max_mark() {
    let s = typical(ASUS);
    s.toggle(DONE);
    s.toggle(DONE);
    act("the code window is restored", |w| {
        w.restore_by_hand(CODE);
        w.activate(BROWSER);
    });
    wait(900);
    s.round_trip(&view());
    check("no extra minimizing", world().get(CODE).minimized <= 2);
}

/// Одно окно открыли в быстром режиме, другое развернули из панели задач.
fn opened_in_fast() {
    const NEW: isize = 0x7A;
    let s = typical(ASUS);
    let v = view();
    s.toggle(DONE);
    act("two windows are opened", |w| {
        w.open_new(Win::new(NEW, "new.exe", Rect::xywh(300, 150, 500, 300), 96));
        w.open_by_hand(CHAT);
    });
    wait(2000);
    s.toggle(DONE);
    let mut z = view();
    rows("desktop", &v, &z, |_| true);
    let new = z.row(NEW).clone();
    check(&format!("the new window grew: {new:?}"), new.rect.near(Rect::xywh(600, 300, 1000, 600)));
    z.order.iter_mut().for_each(|o| o.1.retain(|exe| *exe != new.exe));
    check("the order of the others", z.order == v.order);
}

fn hides_in_tray() {
    let s = typical(ASUS);
    let v = view();
    world().get(CHAT).hides_in_tray = true;
    s.toggle(DONE);
    s.toggle(DONE);
    rows("desktop", &v, &view(), |r| r.hwnd != CHAT);
}

/// Второй щелчок посреди переключения.
fn double(pause: u64) {
    let s = typical(ASUS);
    let v = view();
    s.toggle(pause);
    s.toggle(20_000);
    same("after two clicks", &v, &view());
    s.round_trip(&v);
}

/// Игра закрылась, пошёл возврат в обычный режим, и её запустили снова.
fn game_again(pause: u64) {
    let s = typical(ASUS);
    let v = view();
    s.game(true, DONE);
    hidden("game", &v, &view());
    s.game(false, pause);
    s.game(true, 22_000);
    hidden("game again", &v, &view());
    s.game(false, DONE);
    same("desktop", &v, &view());
}

/// Игра появляется, пока окна ещё возвращаются: фокус у неё не отнимают.
fn game_focus(at: u64) {
    let mut game = Win::new(GAME, GAME_EXE, Rect::xywh(0, 0, 1920, 1080), 96);
    (game.visible, game.framed) = (false, false);
    let s = start(World::new(ASUS, Vec::new()), vec![game], true);
    s.game(true, at);
    act("the game window opens", |w| {
        w.get(GAME).visible = true;
        w.activate(GAME);
    });
    wait(12_000);
    let last = world().fronts.last().copied().unwrap_or_default().1;
    let times = world().fronts.iter().filter(|f| f.1 == GAME).count();
    check("the game keeps the focus", last == GAME && times == 1);
}

/// Пока режим менялся, пользователь открыл новое окно.
fn new_window() {
    const NEW: isize = 0x79;
    let s = typical(ASUS);
    s.toggle(5200);
    act("a window is opened", |w| w.open_new(Win::new(NEW, "new.exe", Rect::xywh(2500, 0, 800, 600), 120)));
    wait(8000);
    check("the new window has the focus", world().front == NEW);
}

fn by_button() {
    let s = typical(ASUS);
    let v = view();
    button(true, 13_000);
    mapped("fast", &v, &view(), 0.5);
    button(false, 13_000);
    same("desktop", &v, &view());
    s.toggle(DONE);
    hidden("fast", &v, &view());
    button(false, 13_000);
    same("desktop by the button after a click", &v, &view());
}

/// Сразу после щелчка нажали кнопку на мониторе.
fn button_after(pause: u64) {
    let s = typical(ASUS);
    let v = view();
    s.toggle(pause);
    button(false, 17_000);
    same("desktop", &v, &view());
}

/// Монитор уснул и проснулся; перед этим окно развернули кнопкой, событий об этом нет.
fn asleep(ms: u64) {
    let _s = typical(ASUS);
    act("the voice window is maximized", |w| w.maximize_by_hand(VOICE));
    wait(1500);
    let v = view();
    act("the monitor sleeps", |w| {
        w.after(0, Event::DualGone);
        w.after(ms, Event::DualBack);
    });
    wait(ms + 13_000);
    same("awake", &v, &view());
}

fn sleep_in_fast() {
    let s = typical(ASUS);
    s.toggle(DONE);
    let v = view();
    act("the monitor sleeps", |w| {
        w.after(0, Event::DualGone);
        w.after(9000, Event::DualBack);
    });
    wait(22_000);
    same("awake", &v, &view());
}

/// Монитор уснул и проснулся на экране блокировки: там раскладку мониторов Windows не отдаёт.
fn sleep_locked() {
    let _s = typical(ASUS);
    let v = view();
    act("the PC is locked, the monitor sleeps", |w| {
        w.locked = true;
        w.after(1000, Event::DualGone);
        w.after(6000, Event::DualBack);
    });
    wait(20_000);
    act("the PC is unlocked", |w| w.after(0, Event::Unlock));
    wait(12_000);
    same("unlocked", &v, &view());
}

/// Соседнего монитора не было, пользователь в это время работал.
fn side_off() {
    let _s = typical(ASUS);
    let v = view();
    act("the side monitor is off", |w| w.after(0, Event::SideOff));
    wait(14_000);
    act("the user works on one monitor", |w| {
        w.move_by_hand(BROWSER, Rect::xywh(50, 60, 1000, 800));
        w.minimize_by_hand(CHAT);
        w.open_by_hand(NOTES);
    });
    wait(3000);
    let w = view();
    act("the side monitor is on", |w| w.after(0, Event::SideOn));
    wait(13_000);
    let z = view();
    rows("left alone", &w, &z, |r| [BROWSER, CHAT, NOTES, CODE].contains(&r.hwnd));
    rows("returned", &v, &z, |r| [VOICE, VIDEO].contains(&r.hwnd));
    check("focus is the same", z.front == NOTES);
}

/// Соседний монитор выключили посреди переключения.
fn side_lost() {
    let s = typical(ASUS);
    s.toggle(DONE);
    s.toggle(1000);
    act("the side monitor is off", |w| w.side = false);
    wait(27_000);
    check("the mode is desktop", !world().fast);
    check("windows are open", all_open());
    check("the browser has the focus", world().front == BROWSER);
}

/// Игра сменила разрешение экрана, а потом вернула: окна остаются за Windows, пока она идёт.
fn game_resolution() {
    let _s = typical(ASUS);
    let v = view();
    act("the game sets its resolution", |w| {
        w.custom = Some((1280, 960));
        w.after(0, Event::SideOn);
    });
    wait(6000);
    act("the game is closed", |w| {
        w.custom = None;
        w.after(0, Event::SideOn);
    });
    wait(13_000);
    same("after the game", &v, &view());
}

/// Монитор не послушался, а позже уснул.
fn deaf() {
    let s = typical(ASUS);
    let v = view();
    world().deaf = true;
    s.toggle(18_000);
    same("not switched", &v, &view());
    act("the browser is moved", |w| w.move_by_hand(BROWSER, Rect::xywh(900, 500, 1500, 1000)));
    wait(1500);
    let v = view();
    act("the monitor sleeps", |w| {
        w.deaf = false;
        w.after(0, Event::DualGone);
        w.after(6000, Event::DualBack);
    });
    wait(19_000);
    same("awake", &v, &view());
}

fn cleaning() {
    let s = typical(ASUS);
    let v = view();
    world().cleaning = true;
    s.toggle(11_000);
    same("refused", &v, &view());
}

/// Монитор возвращается намного позже обычного.
fn late_monitor() {
    let s = typical(ASUS);
    let v = view();
    world().slow = 6000;
    s.toggle(20_000);
    hidden("fast", &v, &view());
    world().slow = 16_000;
    s.toggle(34_000);
    same("desktop", &v, &view());
}

/// Монитор вернулся не в том разрешении.
fn wrong_resolution() {
    let s = typical(ASUS);
    s.toggle(DONE);
    world().custom = Some((2560, 1440));
    s.toggle(30_000);
    check("windows are open", all_open());
    check("the browser has the focus", world().front == BROWSER);
}

fn hung() {
    let s = typical(ASUS);
    let v = view();
    world().get(VOICE).hung_until = ms() + 12_000;
    s.toggle(21_000);
    hidden("the program is alive again", &v, &view());
}

/// Пользователь двигает окна, пока программа ещё присматривает за ними.
fn drag() {
    let s = typical(ASUS);
    s.toggle(DONE);
    s.toggle(8300);
    act("the browser is dragged, the chat is snapped", |w| {
        w.move_by_hand(BROWSER, Rect::xywh(100, 100, 1500, 1000));
        w.get(CHAT).rect = Rect::xywh(0, 0, 1920, 2080);
    });
    let v = view();
    wait(6000);
    rows("left alone", &v, &view(), |r| [BROWSER, CHAT].contains(&r.hwnd));
}

fn exit() {
    let s = typical(ASUS);
    let v = view();
    s.toggle(DONE);
    s.toggle(4200);
    s.quit();
    wait(4000);
    same("after the exit", &v, &view());
}

/// Программу перезапустили в быстром режиме: где стояли окна, она уже не знает, но открыть их должна.
fn restart() {
    let s = typical(ASUS);
    s.toggle(DONE);
    s.quit();
    let s = engine(true);
    wait(1000);
    s.send(Job::Switch(Some(Mode::Desktop), crate::history::By::Tray));
    wait(DONE);
    let v = view();
    check("nothing is outside", v.rows.iter().all(|r| r.on_side() || r.monitor == ASUS.name));
}
