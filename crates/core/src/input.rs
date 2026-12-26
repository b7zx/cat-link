//! How the friend's mouse, keys and buttons travel over a line that loses messages.

/// The friend's side: mouse totals and presses that go out again until the host has them.
pub struct Reins {
    waiting: Vec<String>,
    first: i32,
    x: i32,
    y: i32,
    at: (i32, i32),
    dirty: bool,
    urgent: bool,
}

impl Default for Reins {
    fn default() -> Self {
        Self { waiting: Vec::new(), first: 1, x: 0, y: 0, at: (-1, -1), dirty: false, urgent: false }
    }
}

impl Reins {
    const MOST: usize = 40;

    pub fn dirty(&self) -> bool {
        self.dirty
    }

    pub fn urgent(&self) -> bool {
        self.urgent
    }

    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    pub fn slide(&mut self, dx: i32, dy: i32) {
        self.x = self.x.wrapping_add(dx);
        self.y = self.y.wrapping_add(dy);
        self.dirty = true;
    }

    pub fn point(&mut self, x: i32, y: i32) {
        if self.at != (x, y) {
            self.at = (x, y);
            self.dirty = true;
        }
    }

    pub fn add(&mut self, what: impl Into<String>) {
        self.waiting.push(what.into());
        self.dirty = true;
        self.urgent = true;
    }

    pub fn received(&mut self, last: i32) {
        let n = (i64::from(last) - i64::from(self.first) + 1).clamp(0, self.waiting.len() as i64);
        self.waiting.drain(..n as usize);
        self.first += n as i32;
    }

    /// Drops what's waiting and has the host let go of everything.
    pub fn forget(&mut self) {
        self.first += self.waiting.len() as i32;
        self.waiting = vec!["0".into()];
        self.at = (-1, -1);
        self.dirty = true;
        self.urgent = true;
    }

    pub fn compose(&mut self) -> String {
        self.dirty = false;
        self.urgent = false;
        let mut text = format!("i {} {} {} {} {}", self.x, self.y, self.at.0, self.at.1, self.first);
        for w in self.waiting.iter().take(Self::MOST) {
            text.push(' ');
            text.push_str(w);
        }
        text
    }
}

#[derive(Debug, PartialEq)]
pub enum Step<'a> {
    Move { dx: i32, dy: i32, x: i32, y: i32 },
    Act(Vec<&'a str>),
}

/// The host's side: turns those messages into steps, each press exactly once.
#[derive(Default)]
pub struct Grip {
    seen: Option<(i32, i32)>,
    last: i32,
}

impl Grip {
    pub fn last(&self) -> i32 {
        self.last
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// `parts` is the message split at spaces, with "i" first. Nothing is done with a broken one.
    pub fn take<'a>(&mut self, parts: &[&'a str]) -> Vec<Step<'a>> {
        if !(6..=60).contains(&parts.len()) {
            return Vec::new();
        }
        let mut numbers = [0i32; 5];
        for (n, text) in numbers.iter_mut().zip(&parts[1..6]) {
            let Ok(parsed) = text.parse() else { return Vec::new() };
            *n = parsed;
        }
        let [nx, ny, x, y, first] = numbers;
        if !(-1..=65535).contains(&x) || !(-1..=65535).contains(&y) || first < 1 {
            return Vec::new();
        }
        let (ox, oy) = self.seen.replace((nx, ny)).unwrap_or((nx, ny));
        let near = |new: i32, old: i32| new.wrapping_sub(old).clamp(-8000, 8000);
        let mut steps = vec![Step::Move { dx: near(nx, ox), dy: near(ny, oy), x, y }];
        for (i, act) in (0..).zip(&parts[6..]) {
            let Some(id) = first.checked_add(i) else { break };
            if id > self.last {
                self.last = id;
                steps.push(Step::Act(act.split(':').collect()));
            }
        }
        if steps.len() > 1 {
            steps.push(Step::Move { dx: 0, dy: 0, x, y });
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acts(steps: &[Step]) -> Vec<String> {
        steps.iter().filter_map(|s| if let Step::Act(a) = s { Some(a.join(":")) } else { None }).collect()
    }

    #[test]
    fn presses_arrive_once_even_when_messages_get_lost() {
        let (mut reins, mut grip) = (Reins::default(), Grip::default());
        reins.add("d:KeyW");
        let _lost = reins.compose();
        reins.add("u:KeyW");
        let text = reins.compose();
        let parts: Vec<&str> = text.split(' ').collect();
        assert_eq!(acts(&grip.take(&parts)), ["d:KeyW", "u:KeyW"]);
        assert!(acts(&grip.take(&parts)).is_empty());
        reins.received(grip.last());
        assert_eq!(reins.waiting(), 0);
        reins.add("d:KeyA");
        let text = reins.compose();
        assert_eq!(acts(&grip.take(&text.split(' ').collect::<Vec<_>>())), ["d:KeyA"]);
    }

    #[test]
    fn mouse_totals_make_up_for_lost_messages() {
        let (mut reins, mut grip) = (Reins::default(), Grip::default());
        let mut send = |r: &mut Reins, arrives: bool| {
            let text = r.compose();
            let parts: Vec<&str> = text.split(' ').collect();
            if !arrives {
                return None;
            }
            match grip.take(&parts)[0] {
                Step::Move { dx, dy, .. } => Some((dx, dy)),
                _ => None,
            }
        };
        reins.slide(50, 50);
        assert_eq!(send(&mut reins, true), Some((0, 0)));
        reins.slide(3, -2);
        send(&mut reins, false);
        reins.slide(4, -1);
        assert_eq!(send(&mut reins, true), Some((7, -3)));
        reins.slide(i32::MAX, 0);
        assert_eq!(send(&mut reins, true), Some((8000, 0)));
    }

    #[test]
    fn broken_messages_do_nothing() {
        let mut grip = Grip::default();
        for text in ["i", "i 0 0 0 0", "i 0 0 0 0 0 d:KeyW", "i 0 0 70000 0 1", "i 0 0 -2 0 1", "i x 0 0 0 1", "i 99999999999 0 0 0 1"] {
            assert!(grip.take(&text.split(' ').collect::<Vec<_>>()).is_empty(), "{text}");
        }
        let text = format!("i 0 0 0 0 {} a b c", i32::MAX);
        assert_eq!(acts(&grip.take(&text.split(' ').collect::<Vec<_>>())), ["a"]);
    }

    #[test]
    fn forgetting_lets_go_of_everything() {
        let mut reins = Reins::default();
        reins.add("d:KeyW");
        reins.add("d:KeyA");
        reins.forget();
        assert_eq!(reins.compose(), "i 0 0 -1 -1 3 0");
    }
}
