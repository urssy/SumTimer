//! Timer and stopwatch rules. All times are wall-clock milliseconds passed in by
//! the caller, so deadlines survive suspend and restarts, and tests need no clock.

use serde::{Deserialize, Serialize};

pub const PRESETS: [(&str, u64); 3] = [("10m", 600_000), ("30m", 1_800_000), ("1h", 3_600_000)];
/// Longest timer accepted: 99:59:59.
pub const MAX_MS: u64 = 359_999_000;
pub const MAX_NAME: usize = 40;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    /// Full duration, not yet started.
    Ready,
    Running { deadline: u64 },
    Paused { remaining: u64 },
    /// Finished and waiting to be dismissed.
    Ringing { since: u64 },
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Timer {
    pub id: u64,
    pub name: String,
    pub duration: u64,
    pub phase: Phase,
    /// Start again when dismissed.
    #[serde(default)]
    pub repeat: bool,
    /// Length of the countdown under way (longer than `duration` after adding
    /// time). 0 in state saved by older versions.
    #[serde(default)]
    pub span: u64,
}

impl Timer {
    pub fn remaining(&self, now: u64) -> u64 {
        match self.phase {
            Phase::Ready => self.duration,
            // A clock set backwards must not stretch a timer past its full length.
            Phase::Running { deadline } => {
                let cap = if self.span > 0 { self.span } else { MAX_MS };
                deadline.saturating_sub(now).min(cap)
            }
            Phase::Paused { remaining } => remaining,
            Phase::Ringing { .. } => 0,
        }
    }

    pub fn start(&mut self, now: u64) {
        let left = match self.phase {
            Phase::Ready => {
                self.span = self.duration;
                self.duration
            }
            Phase::Paused { remaining } => remaining,
            _ => return,
        };
        self.phase = Phase::Running { deadline: now.saturating_add(left) };
    }

    pub fn pause(&mut self, now: u64) {
        if let Phase::Running { deadline } = self.phase {
            // Already due: leave it running so the next tick rings it.
            if deadline > now {
                self.phase = Phase::Paused { remaining: self.remaining(now) };
            }
        }
    }

    pub fn reset(&mut self) {
        self.phase = Phase::Ready;
        self.span = 0;
    }

    /// Adds time to a running or paused timer; from ringing this is a snooze.
    pub fn add(&mut self, ms: u64, now: u64) {
        match self.phase {
            Phase::Ready => {
                let was_unnamed = !self.named();
                self.duration = self.duration.saturating_add(ms).min(MAX_MS);
                if was_unnamed {
                    self.name = describe(self.duration);
                }
            }
            Phase::Running { .. } => {
                let rem = self.remaining(now);
                let left = rem.saturating_add(ms).min(MAX_MS);
                self.span = if rem == 0 { left } else { self.span.saturating_add(ms).clamp(left, MAX_MS) };
                self.phase = Phase::Running { deadline: now.saturating_add(left) };
            }
            Phase::Paused { remaining } => {
                let left = remaining.saturating_add(ms).min(MAX_MS);
                self.span = self.span.saturating_add(ms).clamp(left, MAX_MS);
                self.phase = Phase::Paused { remaining: left };
            }
            Phase::Ringing { .. } => {
                self.span = ms.min(MAX_MS);
                self.phase = Phase::Running { deadline: now.saturating_add(self.span) };
            }
        }
    }

    pub fn restart(&mut self, now: u64) {
        self.phase = Phase::Ready;
        self.start(now);
    }

    /// Named by the user, not just after its length.
    pub fn named(&self) -> bool {
        let trimmed = self.name.trim();
        !trimmed.is_empty() && trimmed != describe(self.duration)
    }

    pub fn ringing(&self) -> bool {
        matches!(self.phase, Phase::Ringing { .. })
    }

    /// Fraction of the time still left, 0..=1.
    pub fn fraction_left(&self, now: u64) -> f32 {
        let whole = if self.span > 0 { self.span } else { self.duration };
        (self.remaining(now) as f32 / whole.max(1) as f32).min(1.0)
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Stopwatch {
    pub acc: u64,
    pub started: Option<u64>,
    pub laps: Vec<u64>,
}

impl Stopwatch {
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn elapsed(&self, now: u64) -> u64 {
        self.acc.saturating_add(self.started.map_or(0, |s| now.saturating_sub(s)))
    }
    pub fn current_lap(&self, now: u64) -> u64 {
        self.elapsed(now).saturating_sub(self.laps.iter().copied().fold(0u64, u64::saturating_add))
    }
    pub fn toggle(&mut self, now: u64) {
        if self.running() {
            self.acc = self.elapsed(now);
            self.started = None;
        } else {
            self.started = Some(now);
        }
    }
    /// Lap while running, reset while stopped.
    pub fn lap_or_reset(&mut self, now: u64) {
        if self.running() {
            let lap = self.current_lap(now);
            self.laps.push(lap);
        } else {
            *self = Stopwatch::default();
        }
    }
    /// Indices of the fastest and slowest lap, when there is a difference.
    pub fn extremes(&self) -> Option<(usize, usize)> {
        let min = self.laps.iter().enumerate().min_by_key(|l| l.1)?;
        let max = self.laps.iter().enumerate().max_by_key(|l| l.1)?;
        (min.1 != max.1).then_some((min.0, max.0))
    }
    /// The laps, and the one under way, ready to paste into a spreadsheet.
    pub fn laps_text(&self, now: u64) -> String {
        let mut total = 0u64;
        let mut out = String::from("Lap\tLap time\tTotal");
        let under_way = Some(self.current_lap(now)).filter(|&lap| lap > 0);
        for (i, lap) in self.laps.iter().copied().chain(under_way).enumerate() {
            total = total.saturating_add(lap);
            out += &format!("\n{}\t{}\t{}", i + 1, format_stopwatch(lap), format_stopwatch(total));
        }
        out
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum ThemeChoice {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum Layout {
    #[default]
    Grid,
    Row,
    List,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum Sound {
    #[default]
    Chime,
    Bell,
    Beep,
}

pub const SCALE_RANGE: (u16, u16) = (75, 175);
pub const MAX_TRANSPARENCY: u8 = 80;
pub const ACCENTS: u8 = 8;
pub const DEFAULT_FONT: &str = "Inter";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeChoice,
    /// Index into the colour swatches.
    pub accent: u8,
    /// Percent.
    pub scale: u16,
    pub layout: Layout,
    /// Percent of the glass that lets the desktop through.
    pub transparency: u8,
    pub font: String,
    pub sound: Sound,
    /// Percent.
    pub volume: u8,
    pub tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: ThemeChoice::Auto,
            accent: 0,
            scale: 100,
            layout: Layout::Grid,
            transparency: 0,
            font: DEFAULT_FONT.into(),
            sound: Sound::Chime,
            volume: 70,
            tray: true,
        }
    }
}

impl Settings {
    /// Keeps hand-edited or damaged values usable.
    pub fn clamp(&mut self) {
        self.scale = self.scale.clamp(SCALE_RANGE.0, SCALE_RANGE.1);
        self.transparency = self.transparency.min(MAX_TRANSPARENCY);
        self.volume = self.volume.min(100);
        self.accent %= ACCENTS;
    }
}

/// The corner of the widget that stays put when its size changes, in screen pixels.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub struct Anchor {
    pub x: f32,
    pub y: f32,
    pub right: bool,
    pub bottom: bool,
}

/// Columns, rows and number of timers shown for `n` timers in a space that fits
/// `max_cols` x `max_rows` cells. When some do not fit, the last cell is left
/// for a "+N" count.
pub fn arrange(layout: Layout, n: usize, max_cols: usize, max_rows: usize) -> (usize, usize, usize) {
    let (max_cols, max_rows) = (max_cols.max(1), max_rows.max(1));
    let n_cells = n.max(1);
    let (cols, rows) = match layout {
        Layout::Row => (n_cells.min(max_cols), 1),
        Layout::List => {
            let cols = n_cells.div_ceil(max_rows).min(max_cols);
            (cols, n_cells.div_ceil(cols).min(max_rows))
        }
        Layout::Grid => {
            // Up to four side by side, then about twice as wide as tall.
            let preferred = if n_cells <= 4 { n_cells } else { (2.0 * n_cells as f32).sqrt().ceil() as usize };
            let mut cols = preferred.min(max_cols);
            if n_cells.div_ceil(cols) > max_rows {
                cols = n_cells.div_ceil(max_rows).min(max_cols);
            }
            (cols, n_cells.div_ceil(cols).min(max_rows))
        }
    };
    let room = cols * rows;
    let shown = if n <= room { n } else { room - 1 };
    (cols, rows, shown)
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Book {
    pub timers: Vec<Timer>,
    pub stopwatch: Stopwatch,
    pub next_id: u64,
    pub muted: bool,
    pub stopwatch_tab: bool,
    pub anchor: Option<Anchor>,
    /// Float over other windows instead of sitting on the desktop.
    pub pinned: bool,
    /// Shrunk to the small strip of times at the bottom right.
    pub mini: bool,
    pub settings: Settings,
    /// The saved file could not be read or moved aside: do not write over it.
    #[serde(skip)]
    pub keep_old: bool,
}

impl Default for Book {
    fn default() -> Self {
        Book {
            timers: Vec::new(),
            stopwatch: Stopwatch::default(),
            next_id: 1,
            muted: false,
            stopwatch_tab: false,
            anchor: None,
            pinned: false,
            mini: false,
            settings: Settings::default(),
            keep_old: false,
        }
    }
}

impl Book {
    /// Creates and starts a timer. Returns its id, or None for a zero duration.
    pub fn add(&mut self, name: &str, duration: u64, now: u64) -> Option<u64> {
        if duration == 0 {
            return None;
        }
        let duration = duration.min(MAX_MS);
        let mut id = self.next_id.max(1);
        while self.timers.iter().any(|t| t.id == id) {
            id = if id == u64::MAX { 1 } else { id + 1 };
        }
        self.next_id = if id == u64::MAX { 1 } else { id + 1 };
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
        let name = if name.is_empty() { describe(duration) } else { name };
        let mut timer = Timer { id, name, duration, phase: Phase::Ready, repeat: false, span: 0 };
        timer.start(now);
        self.timers.push(timer);
        Some(id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Timer> {
        self.timers.iter_mut().find(|t| t.id == id)
    }

    pub fn remove(&mut self, id: u64) {
        self.timers.retain(|t| t.id != id);
    }

    /// Silences a finished timer. A repeating one starts over, a named one is
    /// kept ready to run again, and a quick preset timer goes, so dead rings do
    /// not pile up.
    pub fn dismiss(&mut self, id: u64, now: u64) {
        match self.get_mut(id) {
            Some(t) if !t.ringing() => {}
            Some(t) if t.repeat => t.restart(now),
            Some(t) if t.named() => t.reset(),
            Some(_) => self.remove(id),
            None => {}
        }
    }

    /// Moves every due timer to ringing. Returns true if any newly rang.
    pub fn tick(&mut self, now: u64) -> bool {
        let mut rang = false;
        for t in &mut self.timers {
            if let Phase::Running { deadline } = t.phase
                && now >= deadline
            {
                t.phase = Phase::Ringing { since: deadline };
                rang = true;
            }
        }
        rang
    }

    pub fn ringing(&self) -> impl Iterator<Item = &Timer> {
        self.timers.iter().filter(|t| t.ringing())
    }

    /// The computer's clock was moved by `by` (negative is back): move what is
    /// counting with it, so nothing rings early or late and the stopwatch keeps
    /// its time.
    pub fn clock_moved(&mut self, by: i64) {
        let shift = |at: &mut u64| *at = at.saturating_add_signed(by);
        for t in &mut self.timers {
            match &mut t.phase {
                Phase::Running { deadline } => shift(deadline),
                Phase::Ringing { since } => shift(since),
                _ => {}
            }
        }
        if let Some(started) = &mut self.stopwatch.started {
            shift(started);
        }
    }

    pub fn any_running(&self) -> bool {
        self.timers.iter().any(|t| matches!(t.phase, Phase::Running { .. }))
    }
}

/// Seconds in the unit a word names.
fn unit(word: &str) -> Option<u64> {
    match word {
        "h" | "hr" | "hrs" | "hour" | "hours" => Some(3600),
        "m" | "min" | "mins" | "minute" | "minutes" => Some(60),
        "s" | "sec" | "secs" | "second" | "seconds" => Some(1),
        _ => None,
    }
}

/// The time and the name in `start <time> [name]`, where the time may be spread
/// over several words: `2 hr exam`, `1h 30m tea`, `10 minutes break`.
pub fn time_and_name(words: &[String]) -> Option<(u64, String)> {
    let number = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    // A number and the word for its unit, as in "2 hr".
    let pair = |at: usize| {
        let (count, word) = (words.get(at)?, words.get(at + 1)?);
        (number(count) && unit(&word.to_lowercase()).is_some()).then(|| format!("{count} {word}"))
    };
    if words.first().is_some_and(|w| w.is_empty()) {
        return None;
    }
    let (mut time, mut used) = match pair(0) {
        Some(both) => (both, 2),
        None => (words.first()?.clone(), 1),
    };
    let mut ms = parse_duration(&time);
    // A bare number stands alone: whatever follows it is the name.
    while !number(&time) {
        let joined = words.get(used).filter(|w| {
            w.starts_with(|c: char| c.is_ascii_digit()) && w.ends_with(|c: char| c.is_alphabetic())
        });
        let Some((piece, len)) = pair(used).map(|p| (p, 2)).or_else(|| Some((joined?.clone(), 1))) else { break };
        let longer = format!("{time} {piece}");
        // Keep extending across a leading zero unit such as "0m 30s" or "0h 15m".
        if let Some(total) = parse_duration(&longer) {
            (time, ms, used) = (longer, Some(total), used + len);
        } else if ms.is_none() && (len == 2 || {
            let digits = piece.len() - piece.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            digits > 0 && unit(&piece[digits..].to_lowercase()).is_some()
        }) {
            (time, used) = (longer, used + len);
        } else {
            break;
        }
    }
    // A trailing bare number is the next unit down ("1h 30"), unless 0, >= 60 or a name follows.
    if !number(&time) && words[used..].len() == 1 && number(&words[used])
        && words[used].parse::<u64>().is_ok_and(|n| (1..60).contains(&n))
        && let Some(total) = parse_duration(&format!("{time} {}", words[used]))
    {
        ms = Some(total);
        used += 1;
    }
    Some((ms?, words[used..].join(" ")))
}

/// Accepts "25" (minutes), "90s", "1h30m", "1h 5m 10s", "5:00" and "1:30:00".
pub fn parse_duration(text: &str) -> Option<u64> {
    // "5 30" is two numbers, not five hundred and thirty.
    let mut words = text.split_whitespace().peekable();
    while let Some(word) = words.next() {
        let next = words.peek().and_then(|w| w.chars().next());
        if word.ends_with(|c: char| c.is_ascii_digit()) && next.is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    let text = text.trim();
    if text.contains(':') && text.chars().any(char::is_whitespace) {
        return None;
    }
    let text: String = text.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if text.is_empty() {
        return None;
    }
    let number = |s: &str| {
        (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().ok())?
    };
    let secs = if text.contains(':') {
        let raw: Vec<&str> = text.split(':').collect();
        let parts: Vec<u64> = raw.iter().map(|s| number(s)).collect::<Option<_>>()?;
        match (&raw[..], &parts[..]) {
            ([_, ss], [m, s]) if ss.len() == 2 && *s < 60 => m.checked_mul(60)?.checked_add(*s)?,
            ([_, mm, ss], [h, m, s]) if mm.len() == 2 && ss.len() == 2 && *m < 60 && *s < 60 => {
                h.checked_mul(3600)?.checked_add(m * 60 + s)?
            }
            _ => return None,
        }
    } else if let Some(minutes) = number(&text) {
        minutes.checked_mul(60)?
    } else {
        let (mut total, mut last_unit, mut rest) = (0u64, u64::MAX, text.as_str());
        while !rest.is_empty() {
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let (count, after) = rest.split_at(digits);
            let letters = after.len() - after.trim_start_matches(|c: char| c.is_ascii_alphabetic()).len();
            let (word, after) = after.split_at(letters);
            // A number left bare at the end is the next unit down, as in "1h30".
            let unit = match word {
                "" if last_unit == 3600 => 60,
                "" if last_unit == 60 => 1,
                _ => unit(word)?,
            };
            // Each unit at most once, largest first.
            if unit >= last_unit {
                return None;
            }
            last_unit = unit;
            total = total.checked_add(number(count)?.checked_mul(unit)?)?;
            rest = after;
        }
        total
    };
    let ms = secs.checked_mul(1000)?;
    (ms > 0 && ms <= MAX_MS).then_some(ms)
}

/// Countdown text. Rounds up, so 00:00 appears only when time is really up.
pub fn format_countdown(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

pub fn format_stopwatch(ms: u64) -> String {
    let cs = ms / 10;
    let rest = format!("{:02}:{:02}.{:02}", cs / 6000 % 60, cs / 100 % 60, cs % 100);
    if cs >= 360_000 { format!("{}:{rest}", cs / 360_000) } else { rest }
}

/// "1h 30m", used to name unnamed timers.
pub fn describe(ms: u64) -> String {
    let s = ms / 1000;
    let parts = [(s / 3600, "h"), (s / 60 % 60, "m"), (s % 60, "s")];
    let text: Vec<_> = parts.iter().filter(|p| p.0 > 0).map(|p| format!("{}{}", p.0, p.1)).collect();
    if text.is_empty() {
        "0s timer".into()
    } else {
        format!("{} timer", text.join(" "))
    }
}
