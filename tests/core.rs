use sumtimer::core::*;
use sumtimer::store::{self, Command};

const T: u64 = 1_000_000;

fn book_with(ms: u64) -> (Book, u64) {
    let mut b = Book::default();
    let id = b.add("tea", ms, T).unwrap();
    (b, id)
}

#[test]
fn counts_down_and_rings_once() {
    let (mut b, id) = book_with(10_000);
    assert_eq!(b.get_mut(id).unwrap().remaining(T + 4000), 6000);
    assert!(!b.tick(T + 9999));
    assert!(b.tick(T + 10_000));
    assert!(!b.tick(T + 20_000), "must not ring twice");
    assert_eq!(b.ringing().count(), 1);
}

#[test]
fn pause_and_resume_exclude_paused_time() {
    let (mut b, id) = book_with(10_000);
    b.get_mut(id).unwrap().pause(T + 3000);
    assert!(!b.tick(T + 60_000));
    let t = b.get_mut(id).unwrap();
    assert_eq!(t.remaining(T + 60_000), 7000);
    t.start(T + 60_000);
    assert!(!b.tick(T + 66_999));
    assert!(b.tick(T + 67_000));
}

#[test]
fn pausing_an_overdue_timer_still_rings() {
    let (mut b, id) = book_with(1000);
    b.get_mut(id).unwrap().pause(T + 5000);
    assert!(b.tick(T + 5000));
}

#[test]
fn reset_restart_snooze_and_add() {
    let (mut b, id) = book_with(10_000);
    let t = b.get_mut(id).unwrap();
    t.reset();
    assert_eq!((t.phase, t.remaining(T)), (Phase::Ready, 10_000));
    t.add(60_000, T);
    assert_eq!(t.duration, 70_000);
    t.start(T);
    t.add(60_000, T + 1000);
    assert_eq!(t.remaining(T + 1000), 129_000);
    b.tick(T + 500_000);
    let t = b.get_mut(id).unwrap();
    t.start(T + 500_000);
    assert!(t.ringing(), "start does not silence a ringing timer");
    t.add(300_000, T + 500_000);
    assert_eq!(t.remaining(T + 500_000), 300_000);
    t.restart(T);
    assert_eq!(t.remaining(T), 70_000);
}

#[test]
fn several_named_timers_are_independent() {
    let mut b = Book::default();
    let a = b.add("eggs", 5000, T).unwrap();
    let c = b.add("  laundry  ", 9000, T).unwrap();
    let d = b.add("", 1_800_000, T).unwrap();
    assert_eq!(b.get_mut(c).unwrap().name, "laundry");
    assert_eq!(b.get_mut(d).unwrap().name, "30m timer");
    b.tick(T + 5000);
    assert_eq!(b.ringing().map(|t| t.id).collect::<Vec<_>>(), [a]);
    b.tick(T + 9000);
    assert_eq!(b.ringing().count(), 2);
    b.remove(a);
    assert_eq!(b.timers.len(), 2);
    assert_ne!(b.add("x", 1, T).unwrap(), a, "ids are never reused");
}

#[test]
fn dismiss_keeps_named_timers_and_drops_quick_ones() {
    let mut b = Book::default();
    let quick = b.add("", 600_000, T).unwrap();
    let named = b.add("tea", 600_000, T).unwrap();
    b.tick(T + 600_000);
    b.dismiss(quick, T);
    b.dismiss(named, T);
    b.dismiss(999, T);
    assert_eq!(b.timers.len(), 1);
    assert_eq!((b.timers[0].id, b.timers[0].phase), (named, Phase::Ready));
}

#[test]
fn unreadable_state_is_kept_aside() {
    let dir = std::env::temp_dir().join(format!("gt-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.json"), [0xff, 0xfe, 0x00]).unwrap();
    assert_eq!(store::load(&dir), Book::default());
    assert!(dir.join("state.json.bad").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn repeating_timers_start_over_when_dismissed() {
    let (mut b, id) = book_with(10_000);
    b.get_mut(id).unwrap().repeat = true;
    b.tick(T + 10_000);
    b.dismiss(id, T + 12_000);
    let t = b.get_mut(id).unwrap();
    assert_eq!((t.remaining(T + 12_000), t.ringing()), (10_000, false));
}

#[test]
fn added_and_snoozed_time_keeps_the_ring_honest() {
    let (mut b, id) = book_with(10_000);
    let t = b.get_mut(id).unwrap();
    t.add(10_000, T);
    assert_eq!((t.remaining(T), t.span, t.duration), (20_000, 20_000, 10_000));
    assert!((t.fraction_left(T + 10_000) - 0.5).abs() < 0.001);
    assert_eq!(t.remaining(0), 20_000, "clock set backwards");
    b.tick(T + 20_000);
    let t = b.get_mut(id).unwrap();
    t.add(300_000, T + 20_000);
    assert_eq!((t.remaining(T + 20_000), t.fraction_left(T + 20_000)), (300_000, 1.0));
}

#[test]
fn widget_holds_as_many_timers_as_the_screen() {
    use Layout::*;
    assert_eq!(arrange(Grid, 0, 8, 5), (1, 1, 0));
    assert_eq!(arrange(Grid, 3, 8, 5), (3, 1, 3));
    assert_eq!(arrange(Grid, 8, 8, 5), (4, 2, 8));
    assert_eq!(arrange(Grid, 20, 8, 5), (7, 3, 20));
    assert_eq!(arrange(Grid, 40, 8, 5), (8, 5, 40));
    assert_eq!(arrange(Grid, 60, 8, 5), (8, 5, 39), "the rest become +21");
    assert_eq!(arrange(Grid, 6, 2, 5), (2, 3, 6));
    assert_eq!(arrange(Row, 12, 8, 5), (8, 1, 7));
    assert_eq!(arrange(List, 12, 8, 20), (1, 12, 12));
    assert_eq!(arrange(List, 30, 8, 20), (2, 15, 30), "a long list takes another column");
    assert_eq!(arrange(List, 30, 1, 20), (1, 20, 19));
    assert_eq!(arrange(Grid, 5, 0, 0), (1, 1, 0));
    for n in 0..200 {
        for layout in [Grid, Row, List] {
            let (c, r, shown) = arrange(layout, n, 7, 4);
            assert!(c <= 7 && r <= 4 && shown <= n && shown <= c * r, "{layout:?} {n}");
            assert!(shown == n || shown == c * r - 1, "{layout:?} {n}: no space wasted");
        }
    }
}

#[test]
fn settings_are_kept_sensible() {
    let book: Book = serde_json::from_str(r#"{"settings":{"scale":900,"transparency":200,"volume":250,"accent":11}}"#).unwrap();
    let mut s = book.settings;
    s.clamp();
    assert_eq!((s.scale, s.transparency, s.volume, s.accent), (175, 80, 100, 3));
    assert_eq!((s.theme, s.layout, s.font.as_str(), s.tray), (ThemeChoice::Auto, Layout::Grid, "Inter", true));
}

#[test]
fn limits() {
    let mut b = Book::default();
    assert_eq!(b.add("zero", 0, T), None);
    let id = b.add(&"é".repeat(100), u64::MAX, T).unwrap();
    let t = b.get_mut(id).unwrap();
    assert_eq!((t.duration, t.name.chars().count()), (MAX_MS, MAX_NAME));
    t.add(u64::MAX / 2, T);
    assert_eq!(t.remaining(T), MAX_MS);
    assert_eq!(t.remaining(0), MAX_MS, "clock set backwards");
}

#[test]
fn durations_parse() {
    for (text, secs) in [
        ("25", 1500), ("90s", 90), ("1h30m", 5400), ("1H 5M 10S", 3910), ("5:00", 300),
        ("1:30:00", 5400), ("90:00", 5400), ("2h", 7200), ("99:59:59", 359_999),
    ] {
        assert_eq!(parse_duration(text), Some(secs * 1000), "{text}");
    }
    for bad in ["", "0", "0:00", "abc", "5x", "-5", "+5", "1.5h", "1:99", "1:2:3:4", "m", "30m1h",
                "1h1h", "100h", "99999999999999999999", ":", "5:"] {
        assert_eq!(parse_duration(bad), None, "{bad}");
    }
}

#[test]
fn formats() {
    assert_eq!(format_countdown(0), "00:00");
    assert_eq!(format_countdown(1), "00:01");
    assert_eq!(format_countdown(59_001), "01:00");
    assert_eq!(format_countdown(3_600_000), "1:00:00");
    assert_eq!(format_stopwatch(61_234), "01:01.23");
    assert_eq!(format_stopwatch(3_599_999), "59:59.99");
    assert_eq!(format_stopwatch(90_061_230), "25:01:01.23");
}

#[test]
fn stopwatch_laps() {
    let mut s = Stopwatch::default();
    assert_eq!(s.elapsed(T), 0);
    s.toggle(T);
    s.lap_or_reset(T + 2000);
    s.lap_or_reset(T + 6000);
    assert_eq!(s.laps, [2000, 4000]);
    s.toggle(T + 8000);
    assert_eq!(s.elapsed(T + 99_999), 8000);
    s.toggle(T + 20_000);
    assert_eq!((s.elapsed(T + 21_000), s.current_lap(T + 21_000)), (9000, 3000));
    assert_eq!(s.elapsed(0), 8000);
    assert_eq!(s.extremes(), Some((0, 1)));
    assert_eq!(s.laps_text(T + 21_000),
        "Lap\tLap time\tTotal\n1\t00:02.00\t00:02.00\n2\t00:04.00\t00:06.00\n3\t00:03.00\t00:09.00",
        "the lap under way is copied too");
    s.toggle(T + 21_000);
    s.lap_or_reset(T + 21_000);
    assert_eq!(s, Stopwatch::default());
    assert_eq!(s.extremes(), None);
}

#[test]
fn state_with_missing_or_unknown_fields_still_loads() {
    let old = r#"{"timers":[{"id":1,"name":"Tea","duration":1800000,
        "phase":{"Running":{"deadline":5000000}}}],"next_id":3,"from_the_future":true}"#;
    let book: Book = serde_json::from_str(old).unwrap();
    assert_eq!(book.timers[0].phase, Phase::Running { deadline: 5_000_000 });
    assert_eq!((book.next_id, book.timers[0].repeat, book.pinned, book.anchor), (3, false, false, None));
}

#[test]
fn state_persists_and_overdue_rings_after_restart() {
    let dir = std::env::temp_dir().join(format!("gt-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(store::load(&dir), Book::default());
    let (b, _) = book_with(10_000);
    store::save(&dir, &b).unwrap();
    let mut loaded = store::load(&dir);
    assert_eq!(loaded, b);
    assert!(loaded.tick(T + 86_400_000), "fires on next launch");

    std::fs::write(dir.join("state.json"), "{broken").unwrap();
    assert_eq!(store::load(&dir), Book::default());
    assert!(dir.join("state.json.bad").exists(), "corrupt file is kept");

    store::send(&dir, &Command::Start { name: "a".into(), ms: 1 }).unwrap();
    store::send(&dir, &Command::Show).unwrap();
    assert_eq!(store::receive(&dir), [Command::Start { name: "a".into(), ms: 1 }, Command::Show]);
    assert!(store::receive(&dir).is_empty());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reset_forgets_added_time() {
    let mut book = Book::default();
    let id = book.add("tea", 600_000, 0).unwrap();
    book.get_mut(id).unwrap().add(60_000, 0);
    book.get_mut(id).unwrap().reset();
    assert_eq!(book.get_mut(id).unwrap().fraction_left(0), 1.0);
}

#[test]
fn times_can_be_written_as_people_say_them() {
    for (text, secs) in [("5 min", 300), ("10 minutes", 600), ("1 hr", 3600), ("2 hours 5 mins", 7500),
        ("1h30", 5400), ("1m30", 90), ("45 sec", 45)] {
        assert_eq!(parse_duration(text), Some(secs * 1000), "{text}");
    }
    for text in ["min", "5 days", "1m1h", "5s30", "1h30!"] {
        assert_eq!(parse_duration(text), None, "{text}");
    }
}

#[test]
fn start_reads_a_time_spread_over_words() {
    let split = |line: &str| time_and_name(&line.split(' ').map(String::from).collect::<Vec<_>>());
    assert_eq!(split("25m tea"), Some((1_500_000, "tea".into())));
    assert_eq!(split("1h 30m green tea"), Some((5_400_000, "green tea".into())));
    assert_eq!(split("10 minutes break"), Some((600_000, "break".into())));
    assert_eq!(split("5 10 reps"), Some((300_000, "10 reps".into())));
    assert_eq!(split("90 s"), Some((90_000, "".into())));
    assert_eq!(split("2 hr exam"), Some((7_200_000, "exam".into())));
    assert_eq!(split("2 hours 5 mins"), Some((7_500_000, "".into())));
    assert_eq!(split("1 hour 30 minutes call"), Some((5_400_000, "call".into())));
    assert_eq!(split("5 100m sprint"), Some((300_000, "100m sprint".into())));
    assert_eq!(split("1h 30"), Some((5_400_000, "".into())));
    assert_eq!(split("1 hour 30"), Some((5_400_000, "".into())));
    assert_eq!(split("5 min 30"), Some((330_000, "".into())));
    assert_eq!(split("1h 30 pushups"), Some((3_600_000, "30 pushups".into())));
    assert_eq!(split("5s 30"), Some((5_000, "30".into())));
    assert_eq!(parse_duration("5 30"), None);
    assert_eq!(split("tea"), None);
}

#[test]
fn a_clock_set_back_does_not_delay_the_alarm() {
    let mut book = Book::default();
    book.add("tea", 600_000, 10_000_000);
    book.stopwatch.toggle(10_000_000);
    // One minute passes, then the clock goes back an hour.
    let now = 10_060_000 - 3_600_000;
    book.clock_moved(-3_600_000);
    assert_eq!(book.timers[0].remaining(now), 540_000);
    assert_eq!(book.stopwatch.elapsed(now), 60_000);
    assert!(book.tick(now + 540_000));
}

#[test]
fn a_clock_set_forward_does_not_ring_early() {
    let mut book = Book::default();
    book.add("tea", 600_000, 10_000_000);
    book.stopwatch.toggle(10_000_000);
    book.clock_moved(3_600_000);
    let now = 10_060_000 + 3_600_000;
    assert!(!book.tick(now));
    assert_eq!((book.timers[0].remaining(now), book.stopwatch.elapsed(now)), (540_000, 60_000));
}

#[test]
fn dismiss_ignores_non_ringing_timers() {
    let mut b = Book::default();
    let quick = b.add("", 10_000, T).unwrap();
    let named = b.add("tea", 10_000, T).unwrap();
    b.dismiss(quick, T + 1000);
    b.dismiss(named, T + 1000);
    assert_eq!(b.timers.len(), 2);
    assert!(matches!(b.get_mut(quick).unwrap().phase, Phase::Running { .. }));
    b.get_mut(named).unwrap().pause(T + 2000);
    b.dismiss(named, T + 2000);
    assert!(matches!(b.get_mut(named).unwrap().phase, Phase::Paused { .. }));
    b.get_mut(named).unwrap().reset();
    b.dismiss(named, T + 2000);
    assert_eq!(b.get_mut(named).unwrap().phase, Phase::Ready);
}

#[test]
fn unnamed_ready_and_blank_names_stay_unnamed() {
    let mut b = Book::default();
    let id = b.add("", 600_000, T).unwrap();
    let t = b.get_mut(id).unwrap();
    t.reset();
    t.add(60_000, T);
    assert_eq!(t.name, "11m timer");
    assert!(!t.named());
    t.name = "   ".into();
    assert!(!t.named());
    assert_eq!(describe(500), "0s timer");
}

#[test]
fn clock_moved_shifts_ringing_since() {
    let mut b = Book::default();
    b.add("tea", 10_000, 10_000_000);
    assert!(b.tick(10_010_000));
    b.clock_moved(-3_600_000);
    assert_eq!(b.timers[0].phase, Phase::Ringing { since: 10_010_000 - 3_600_000 });
}

#[test]
fn load_sanitizes_timers_and_next_id() {
    let dir = std::env::temp_dir().join(format!("gt-san-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let bad = format!(
        r#"{{"timers":[{{"id":5,"name":"a\nb{}","duration":0,"span":99999999999,"phase":"Ready"}}],"next_id":2}}"#,
        "x".repeat(80)
    );
    std::fs::write(dir.join("state.json"), bad).unwrap();
    let loaded = store::load(&dir);
    assert_eq!(loaded.next_id, 6);
    assert_eq!(loaded.timers[0].duration, 1);
    assert_eq!(loaded.timers[0].span, MAX_MS);
    assert_eq!(loaded.timers[0].name.chars().count(), MAX_NAME);
    assert!(!loaded.timers[0].name.chars().any(char::is_control));
    // Single id == u64::MAX must wrap next_id to 1 so add() never collides.
    std::fs::write(dir.join("state.json"), r#"{"timers":[{"id":18446744073709551615,"name":"max","duration":60000,"phase":"Ready"}],"next_id":18446744073709551615}"#).unwrap();
    let mut max_book = store::load(&dir);
    assert_eq!(max_book.next_id, 1);
    let new_id = max_book.add("a\nb\x1b", 60_000, T).unwrap();
    assert_ne!(new_id, u64::MAX);
    assert!(!max_book.get_mut(new_id).unwrap().name.chars().any(char::is_control));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn leading_zero_units_and_trimmed_names_and_overdue_add() {
    let split = |line: &str| time_and_name(&line.split(' ').map(String::from).collect::<Vec<_>>());
    assert_eq!(split("0m 30s"), Some((30_000, "".into())));
    assert_eq!(split("0h 15m tea"), Some((900_000, "tea".into())));
    assert_eq!(split("0 h 30 m"), Some((1_800_000, "".into())));
    assert_eq!(split("1h 99"), Some((3_600_000, "99".into())));
    assert_eq!(split("1h 0"), Some((3_600_000, "0".into())));
    assert_eq!(parse_duration("1 : 30"), None);
    assert_eq!(parse_duration(" 5:00 "), Some(300_000));
    assert_eq!(time_and_name(&["".into(), "5m".into()]), None);
    assert_eq!(parse_duration("1:000"), None);
    assert_eq!(parse_duration("1:0:0"), None);
    assert_eq!(parse_duration("5:0"), None);

    let mut b = Book::default();
    let id = b.add("", 600_000, T).unwrap();
    let t = b.get_mut(id).unwrap();
    t.name = "10m timer ".into();
    assert!(!t.named());
    // Overdue running timer +1m resets span to 1m (matching ringing snooze).
    t.add(60_000, T + 700_000);
    assert_eq!((t.remaining(T + 700_000), t.span), (60_000, 60_000));
}

#[test]
fn load_deduplicates_ids_and_clamps_paused_and_send_is_unique() {
    let dir = std::env::temp_dir().join(format!("gt-dup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let json = r#"{"timers":[
        {"id":3,"name":"a","duration":60000,"span":60000,"phase":{"Paused":{"remaining":99999999999}}},
        {"id":3,"name":"b","duration":60000,"span":60000,"phase":"Ready"}
    ],"next_id":3}"#;
    std::fs::write(dir.join("state.json"), json).unwrap();
    let loaded = store::load(&dir);
    assert_eq!(loaded.timers[0].id, 3);
    assert_ne!(loaded.timers[1].id, 3);
    assert_eq!(loaded.timers[0].phase, Phase::Paused { remaining: MAX_MS });
    assert!(loaded.next_id > loaded.timers[1].id);
    let p1 = store::send(&dir, &Command::Show).unwrap();
    let p2 = store::send(&dir, &Command::Show).unwrap();
    assert_ne!(p1, p2);
    assert_eq!(store::receive(&dir).len(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn unreadable_io_error_preserves_original_bytes_across_load_add_save() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("gt-perm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let state = dir.join("state.json");
    let original = br#"{"timers":[{"id":9,"name":"keep me","duration":60000,"span":60000,"phase":"Ready"}],"next_id":10}"#;
    std::fs::write(&state, original).unwrap();
    std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Skip if running as root (chmod 000 is still readable).
    if std::fs::read(&state).is_err() {
        let mut book = store::load(&dir);
        book.add("new", 60_000, T).unwrap();
        store::save(&dir, &book).unwrap();
        let backup = dir.join("state.json.bad");
        assert!(backup.exists(), "original unreadable state must be moved aside");
        std::fs::set_permissions(&backup, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(), original);
    } else {
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_moved_aside_is_never_written_over() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("sumtimer-locked-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("state.json"), "not a book").unwrap();
    let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    let book = store::load(&dir);
    mode(0o700);
    assert!(store::save(&dir, &book).is_err());
    assert_eq!(std::fs::read_to_string(dir.join("state.json")).unwrap(), "not a book");
    std::fs::remove_dir_all(&dir).unwrap();
}
