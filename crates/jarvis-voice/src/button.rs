pub fn event(line: &str, key: u16) -> Option<bool> {
    let mut fields = line.split_whitespace().rev();
    let value = fields.next()?;
    if u16::from_str_radix(fields.next()?, 16).ok()? != key || fields.next()? != "0001" {
        return None;
    }
    match value {
        "00000001" => Some(true),
        "00000000" => Some(false),
        _ => None,
    }
}
#[derive(Default)]
pub struct Button {
    pub tap: bool,
    down: Option<u64>,
    started: Option<u64>,
}
#[derive(Debug, PartialEq)]
pub enum Action {
    Idle,
    Interrupt,
    Start,
    Stop,
}
impl Button {
    pub fn tick(&mut self, key: Option<bool>, now: u64) -> Action {
        use Action::*;
        if self.started.is_some_and(|t| now.saturating_sub(t) >= 29000) {
            self.started = None;
            self.down = None;
            return Stop;
        }
        match key {
            Some(true) if self.down.is_none() => {
                self.down = Some(now);
                if !self.tap {
                    return Interrupt;
                }
                if self.started.take().is_some() {
                    return Stop;
                }
                self.started = Some(now);
                return Start;
            }
            Some(false) => {
                self.down = None;
                if !self.tap && self.started.take().is_some() {
                    return Stop;
                }
            }
            None if !self.tap
                && self.started.is_none()
                && self.down.is_some_and(|d| now.saturating_sub(d) >= 700) =>
            {
                self.started = Some(now);
                return Start;
            }
            _ => (),
        }
        Idle
    }
}
