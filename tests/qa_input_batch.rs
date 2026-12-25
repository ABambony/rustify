use rust_glass::{Context, Response, rect, vec2};
use rust_glass::input::{Event, Key, Modifiers};
use rust_glass::widgets::{panel::region, text_edit::TextEdit};

fn frame(ctx: &mut Context, text: &mut String, ev: &[Event]) -> Response {
    let now = ctx.time + 0.1;
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, now, ev);
    let r = region(ctx, "qa-field", rect(0.0, 0.0, 400.0, 180.0), |ui| {
        ui.add(TextEdit::new(text))
    });
    ctx.end_frame();
    r
}
fn focused() -> (Context, String) {
    let (mut ctx, mut text) = (Context::new(), String::new());
    frame(&mut ctx, &mut text, &[]);
    let r = frame(&mut ctx, &mut text, &[Event::Key(Key::Tab)]);
    assert!(r.focused, "test fixture failed to acquire focus");
    (ctx, text)
}
#[test]
fn a_fresh_f11_after_a_repeat_is_not_a_repeat_itself() {
    let mut ctx = Context::new();
    let mut seen = Vec::new();
    for i in 0..3 {
        let ev = [Event::Repeat(Key::Char('a')), Event::Key(Key::F(11))];
        ctx.begin_frame(vec2(400.0, 180.0), 1.0, 0.1 * (i + 1) as f64,
            if i == 0 { &ev } else { &[] });
        seen.extend(ctx.input.keys.iter().map(|&(k, _)| (k, ctx.input.repeat)));
        ctx.end_frame();
    }
    assert_eq!(seen, vec![(Key::Char('a'), true), (Key::F(11), false)],
        "fresh press must not inherit the prior key's repeat status");
}
fn click_left_then_backspace(batched: bool) -> String {
    let (mut ctx, mut text) = focused();
    let r = frame(&mut ctx, &mut text, &[Event::Text("ABCD".into())]);
    let p = vec2(r.rect.min.x + 2.0, (r.rect.min.y + r.rect.max.y) * 0.5);
    if batched {
        frame(&mut ctx, &mut text, &[Event::PointerMoved(p), Event::PointerDown,
            Event::Key(Key::Backspace), Event::PointerUp]);
    } else {
        assert!(frame(&mut ctx, &mut text, &[Event::PointerMoved(p), Event::PointerDown]).pressed);
        frame(&mut ctx, &mut text, &[Event::Key(Key::Backspace)]);
        frame(&mut ctx, &mut text, &[Event::PointerUp]);
    }
    for _ in 0..4 { frame(&mut ctx, &mut text, &[]); }
    text
}
#[test]
fn pointer_caret_change_precedes_queued_backspace() {
    let serial = click_left_then_backspace(false);
    assert_eq!(serial, "ABCD", "control: cursor was moved to start before Backspace");
    assert_eq!(click_left_then_backspace(true), serial,
        "same ordered pointer/key events must edit the same caret when batched");
}
#[test]
fn physical_position_reports_last_symbol_and_clears_next_frame() {
    let mut ctx = Context::new();
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, 0.1, &[
        Event::Place('1'), Event::Key(Key::Char('!')),
        Event::Place('2'), Event::Key(Key::Char('@'))]);
    assert_eq!(ctx.input.keys.len(), 2);
    assert_eq!(ctx.input.place, Some('2'));
    ctx.end_frame();
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, 0.2, &[]);
    assert_eq!(ctx.input.place, None);
    assert!(ctx.input.keys.is_empty());
    ctx.end_frame();
}
fn fields(ctx: &mut Context, a: &mut String, b: &mut String, ev: &[Event]) -> (Response, Response) {
    let now = ctx.time + 0.1;
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, now, ev);
    let r = region(ctx, "qa-fields", rect(0.0, 0.0, 400.0, 180.0), |ui| {
        let first = ui.add(TextEdit::new(a));
        let second = ui.add(TextEdit::new(b));
        (first, second)
    });
    ctx.end_frame();
    r
}
#[test]
fn input_around_tab_and_shift_tab_stays_in_the_correct_fields() {
    let (mut ctx, mut a, mut b) = (Context::new(), String::new(), String::new());
    fields(&mut ctx, &mut a, &mut b, &[]);
    assert!(fields(&mut ctx, &mut a, &mut b, &[Event::Key(Key::Tab)]).0.focused);
    fields(&mut ctx, &mut a, &mut b, &[
        Event::Text("A".into()), Event::Key(Key::Tab), Event::Text("B".into()),
        Event::Modifiers(Modifiers { shift: true, ..Default::default() }), Event::Key(Key::Tab),
        Event::Modifiers(Modifiers::default()), Event::Text("C".into())]);
    for _ in 0..6 { fields(&mut ctx, &mut a, &mut b, &[]); }
    assert_eq!((a.as_str(), b.as_str()), ("AC", "B"));
}
#[test]
fn focus_loss_cancels_a_pointer_press_without_a_click() {
    let mut ctx = Context::new();
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, 0.1, &[
        Event::PointerMoved(vec2(10.0, 10.0)), Event::PointerDown, Event::Focus(false)]);
    assert!(ctx.input.pressed && ctx.input.down && ctx.input.focused);
    ctx.end_frame();
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, 0.2, &[]);
    assert!(!ctx.input.down && ctx.input.released && ctx.input.canceled && !ctx.input.focused);
    ctx.end_frame();
    ctx.begin_frame(vec2(400.0, 180.0), 1.0, 0.3, &[Event::Focus(true)]);
    assert!(ctx.input.focused && !ctx.input.pressed && !ctx.input.released && !ctx.input.canceled);
    ctx.end_frame();
}
#[test]
fn ime_preedit_does_not_delete_selection_and_commit_replaces_it_once() {
    let (mut ctx, mut text) = focused();
    frame(&mut ctx, &mut text, &[Event::Text("abc".into()), Event::Key(Key::Home),
        Event::Modifiers(Modifiers { shift: true, ..Default::default() }),
        Event::Key(Key::Right), Event::Key(Key::Right), Event::Modifiers(Modifiers::default())]);
    frame(&mut ctx, &mut text, &[Event::Preedit("q".into(), Some((0, 1))), Event::Key(Key::Delete)]);
    assert_eq!(text, "abc", "composition owns Delete; committed field not yet changed");
    frame(&mut ctx, &mut text, &[Event::Preedit(String::new(), None), Event::Text("界".into()),
        Event::Preedit("ㄱ".into(), None)]);
    assert_eq!(text, "界c");
    frame(&mut ctx, &mut text, &[Event::Preedit(String::new(), None)]);
    assert_eq!(text, "界c", "following preedit was cancelled, not committed twice");
}
fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *state >> 32
}
#[test]
fn seeded_batched_text_edit_matches_simple_unicode_token_oracle() {
    let tokens = ["a", "Z", "é", "🦀", " "];
    for seed in [0x51a9u64, 0x0dd5u64, 0x77ccu64] {
        let (mut ctx, mut text) = focused();
        let mut state = seed;
        let (mut expected, mut at) = (Vec::<&str>::new(), 0usize);
        for batch in 0..48 {
            let mut ev = Vec::new();
            for _ in 0..1 + random(&mut state) % 5 {
                match random(&mut state) % 8 {
                    0..=3 => {
                        let t = tokens[(random(&mut state) % tokens.len() as u64) as usize];
                        expected.insert(at, t); at += 1;
                        ev.push(if random(&mut state) % 3 == 0 { Event::Paste(t.into()) } else { Event::Text(t.into()) });
                    }
                    4 => { at = 0; ev.push(Event::Key(Key::Home)); }
                    5 => { at = expected.len(); ev.push(Event::Key(Key::End)); }
                    6 => { if at > 0 { at -= 1; expected.remove(at); } ev.push(Event::Key(Key::Backspace)); }
                    _ => { if at < expected.len() { expected.remove(at); } ev.push(Event::Key(Key::Delete)); }
                }
            }
            frame(&mut ctx, &mut text, &ev);
            assert_eq!(text, expected.iter().copied().collect::<String>(),
                "seed={seed:#x}, reproduction batch={batch}, events={ev:?}");
        }
    }
}
