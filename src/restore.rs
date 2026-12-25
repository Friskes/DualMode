//! Возврат окон на места после смены мониторов.
//!
//! Windows перекладывает окна не разом: до каждого доходит, когда его программа разберёт сообщение о новых мониторах,
//! от 0.1 до 3.5 с. Окно, возвращённое раньше, она сдвинула бы снова, поэтому каждое ждёт своего сдвига отдельно.

use crate::config::Config;
use crate::geom::Rect;
use crate::layout::{Layout, Place, Show, WinId};
use crate::log;
use crate::signals::{SIGNALS, now};
use crate::wins;
use std::sync::atomic::Ordering;

/// Последней окна двигает панель задач: она встаёт на место через 3-5 с после возврата монитора.
const GUARD: u64 = 8000;
/// Сколько всего ждать программу, которая зависла и не отпускает своё окно.
const LIMIT: u64 = 20000;
/// Полноэкранному окну нужно время переварить системный сдвиг, прежде чем двигать его дальше.
const CALM: u64 = 300;
/// Новый масштаб приходит окну через 60-400 мс после нового места. Команда, посланная между ними, дала бы ему размер
/// в чужом масштабе.
const SOFT: u64 = 80;
const SLOW: u64 = 700;
/// Программа, которая при переносе на другой монитор снимает полный экран, делает это до 1.3 с. Нажатая раньше F11
/// пропадает или только мешает.
const LEFT: u64 = 2000;
/// Смены места, которые идут чаще, - один и тот же сдвиг: сначала окно получает новое место, потом новый масштаб.
const SAME: u64 = 200;
/// Окна сдвигаются почти разом. Столько после последнего ждать тех, чьё место в новых координатах то же самое.
const QUIET: u64 = 500;
const NO_WAVE: u64 = 3500;
/// Столько ждать второго сдвига окна, программа которого поздно узнала о пропаже монитора, и столько же
/// присматривать после последней команды: сдвиг может прийти и после неё.
const LATE: u64 = 3000;
/// Программа ответила после команды, а окно ещё не на месте: столько ждать до повтора. Браузеру нужно до 0.7 с.
const AGAIN: u64 = 1200;
const REST: u64 = 1000;
/// Дольше этого остальные окна не ждут одну медленную программу.
const PATIENCE: u64 = 5000;
const TRIES: u32 = 4;
const ORDERS: u32 = 10;

struct Pending<'a> {
    place: &'a Place,
    /// Последнее замеченное место: по его смене видно, что система до окна дошла.
    spot: Rect,
    moved: Option<u64>,
    /// Сколько сдвигов ещё впереди. Пропажу и возврат монитора программа разбирает по очереди: окно, которое к возврату
    /// не сдвинулось с места, сдвинется дважды. Единственный монитор пропал - ехать некуда, сдвиг один.
    stages: u32,
    /// Когда программа ответила. Пока она занята, команды копятся в её очереди, и повтор только заставил бы окно
    /// несколько раз свернуться и развернуться.
    answered: Option<u64>,
    tries: u32,
    stepped: u64,
    /// Сколько раз исправлено место, куда встанет развёрнутое окно, если его уменьшить.
    fixes: u32,
    /// С какого момента окно на месте.
    here: Option<u64>,
    /// Простояло на месте дольше `REST`: если потом ушло сразу за движением руки, это сделал пользователь.
    rested: bool,
    /// С какого момента окно, которое было во весь экран, стоит с рамкой.
    left: Option<u64>,
    /// Дальше окном распоряжается пользователь или сама программа.
    free: bool,
}

impl<'a> Pending<'a> {
    fn new(place: &'a Place, alone: bool) -> Self {
        let spot = place.spot();
        let stages = if spot == place.was && !alone { 2 } else { 1 };
        Self {
            place,
            spot,
            moved: None,
            stages,
            answered: None,
            tries: 0,
            stepped: 0,
            fixes: 0,
            here: None,
            rested: false,
            left: None,
            free: false,
        }
    }

    /// Система уже переложила это окно; `wave_over` - остальные она переложила.
    fn swept(&mut self, wave_over: bool) -> bool {
        let spot = self.place.spot();
        if spot != self.spot {
            if self.moved.is_none_or(|t| now() - t > SAME) {
                self.stages = self.stages.saturating_sub(1);
            }
            (self.spot, self.moved) = (spot, Some(now()));
        }
        match self.moved {
            None => wave_over && self.answered(0),
            Some(t) if self.stages > 0 => now() - t > LATE,
            Some(t) => {
                let quiet = now() - t;
                quiet >= if self.place.full { CALM } else { SOFT } && (quiet >= SLOW || self.place.is_scaled())
            }
        }
    }

    /// Когда система сдвинула окно в последний раз.
    fn swept_at(&self) -> Option<u64> {
        self.moved.filter(|_| self.stages == 0)
    }

    /// Программа ответила не меньше `ms` назад.
    fn answered(&mut self, ms: u64) -> bool {
        if self.answered.is_none() && self.place.answers() {
            self.answered = Some(now());
        }
        self.answered.is_some_and(|t| now() - t >= ms)
    }

    fn step(&mut self) {
        self.place.step();
        (self.tries, self.stepped, self.answered) = (self.tries + 1, now(), None);
    }

    /// Проверяет окно и, если пора, двигает его. `true` - окно ещё не на месте.
    fn check(&mut self, wave_over: bool, by_hand: bool) -> bool {
        let p = self.place;
        self.free |= SIGNALS.is_touched(p.id.hwnd);
        if self.free {
            return false;
        }
        if self.tries == 0 && !self.rested {
            if !self.swept(wave_over) {
                return true;
            }
            if !p.done() {
                self.step();
                return true;
            }
        }
        if p.done() {
            let since = *self.here.get_or_insert(now());
            if now() - since >= REST {
                self.rested = true;
                if self.fixes < TRIES && p.fix_normal() {
                    (self.here, self.fixes) = (Some(now()), self.fixes + 1);
                }
            }
            self.answered = None;
            return false;
        }
        let hidden = p.show == Show::Min;
        if self.rested && (!p.same_show() || (by_hand && !hidden && SIGNALS.work_area_at() + REST < now())) {
            self.free = true;
            return false;
        }
        self.here = None;
        if self.answered(AGAIN) && self.tries < TRIES {
            self.step();
        }
        true
    }
}

pub struct Restore<'a> {
    places: &'a [Place],
    /// Окна перед сменой мониторов.
    shot: &'a Layout,
    pending: Vec<Pending<'a>>,
    active: Option<WinId>,
    /// Возвращать и порядок окон друг над другом. Он нарушается и потом: программы сами всплывают наверх. Когда
    /// пользователь переключился на другое окно, порядок уже его.
    arrange: bool,
    orders: u32,
    config: Config,
    begin: u64,
    /// Система двигать окна не будет: мониторы или хотя бы основной из них не менялись.
    still: bool,
    shown: bool,
    hand: ((i32, i32), bool),
    /// Когда пользователь в последний раз трогал мышь или клавишу Win.
    hand_at: u64,
}

impl<'a> Restore<'a> {
    pub fn new(places: &'a [Place], shot: &'a Layout, active: Option<WinId>, arrange: bool, config: Config) -> Self {
        Self {
            places,
            shot,
            pending: places.iter().map(|p| Pending::new(p, shot.screens.len() == 1)).collect(),
            active,
            arrange,
            orders: 0,
            config,
            begin: now(),
            still: false,
            shown: false,
            hand: wins::hand(),
            hand_at: 0,
        }
    }

    pub fn still(self, still: bool) -> Self {
        Self { still, ..self }
    }

    /// Один проход; `false` - присматривать больше не нужно.
    pub fn tick(&mut self) -> bool {
        let last = self.pending.iter().filter_map(Pending::swept_at).max();
        let wave_over = self.still || last.is_some_and(|t| now() - t > QUIET) || now() - self.begin > NO_WAVE;
        let hand = wins::hand();
        if hand != self.hand || hand.1 {
            (self.hand, self.hand_at) = (hand, now());
        }
        let by_hand = self.hand_at + REST > now();
        let mut away = 0;
        for w in &mut self.pending {
            away += u32::from(w.check(wave_over, by_hand) && w.place.show != Show::Min);
        }
        self.refill();
        let late = !self.shown && now() - self.begin > PATIENCE;
        let by_user = self.shown && wins::front().is_some_and(|f| Some(f) != self.active);
        self.arrange &= !by_user && self.orders < ORDERS;
        if self.arrange && (away == 0 || late || self.shown) {
            self.orders += u32::from(wins::stack(self.places));
        }
        if !self.shown && (away == 0 || late) {
            self.shown = true;
            self.focus();
            SIGNALS.busy.store(false, Ordering::Relaxed);
            let visible = self.places.iter().filter(|p| p.show != Show::Min).count();
            log!(PLACED, now() - self.begin, visible, away);
        }
        let last_step = self.pending.iter().map(|w| w.stepped).max().unwrap_or(0);
        let calm_at = (self.begin + GUARD).max(last_step + LATE);
        now() < self.begin + LIMIT && (away > 0 || now() < calm_at)
    }

    /// Все окна, и свёрнутые тоже, встали на места или ждать их уже незачем. Развёрнутому нужно ещё и постоять: лишь
    /// потом ему возвращается место, куда оно встанет, если его уменьшить.
    pub fn settled(&self) -> bool {
        let ready = |w: &Pending| w.free || w.rested || (w.here.is_some() && w.place.show != Show::Max);
        let refilled = self.pending.iter().all(|w| w.free || w.left.is_none());
        refilled && (now() - self.begin > PATIENCE || self.pending.iter().all(ready))
    }

    /// Отдаёт фокус прежнему окну, если за время переключения не открылось новое: его открыл пользователь.
    fn focus(&self) {
        let fresh = wins::front().is_some_and(|f| self.shot.find(f).is_none());
        if let Some(a) = self.active.filter(|_| !fresh && !wins::in_game(&self.config)) {
            wins::activate(a);
        }
    }

    /// Окна, которые сами вышли из полного экрана, возвращает туда.
    fn refill(&mut self) {
        for w in &mut self.pending {
            w.left = w.place.left_full().then(|| w.left.unwrap_or(now()));
        }
        let left = |w: &&mut Pending| !w.free && w.here.is_some() && w.left.is_some_and(|t| now() - t >= LEFT);
        let Some(w) = self.pending.iter_mut().find(left) else { return };
        w.free = true;
        if !wins::in_game(&self.config) {
            let front = wins::front();
            if wins::full_again(w.place) {
                log!(REFILLED, w.place.exe);
            } else {
                log!(NOT_REFILLED, w.place.exe);
            }
            front.map(wins::activate);
        }
    }

    pub fn report(&self) {
        for w in self.pending.iter().filter(|w| !w.free && w.place.same_show() && !w.place.done()) {
            log!(MISSED, w.place.exe, w.place.rect, w.place.spot());
        }
        for w in self.pending.iter().filter(|w| w.tries > 1) {
            log!(RETRIED, w.tries, w.place.exe);
        }
    }
}
