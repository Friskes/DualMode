//! Журнал движка: в симуляторе он идёт на экран.

pub fn line(s: &str) {
    crate::say(s);
}

#[macro_export]
macro_rules! log {
    ($line:ident $(, $value:expr)*) => {
        $crate::journal::line(&$crate::history::fill($crate::history::$line, &[$(&$value),*]))
    };
}
