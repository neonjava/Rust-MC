//! Unit tests for the texts of commands.
//!
//! Why: a wrong gap or place would show players nonsense.

use super::*;

#[test]
fn mistakes_show_the_line_up_to_their_place() {
    let shown = |line: &str, at| {
        let mistake = Mistake::new("command.unknown.argument", vec![]).at(at);
        let told: Vec<String> = mistake.told(line).iter().map(plain).collect();
        assert_eq!(told[0], "Wrong argument for this command");
        told[1].clone()
    };
    assert_eq!(shown("time foo", 5), "time foo<-- here");
    assert_eq!(shown("time set 5 6", 11), "...ime set 5 6<-- here");
    assert_eq!(shown("", 0), "<-- here");
    // Characters count, not bytes.
    assert_eq!(shown("say ☃☃☃☃☃☃☃☃☃☃", 14), "...☃☃☃☃☃☃☃☃☃☃<-- here");

    let told = Mistake::new("command.unknown.argument", vec![]).at(5);
    let told = told.told("time foo");
    let place = &told[1].get("extra").and_then(Tag::as_list).expect("a text")[0];
    let parts = place.get("extra").and_then(Tag::as_list).expect("parts");
    assert_eq!(parts[0], text("time "));
    assert_eq!(parts[1].get("underlined"), Some(&Tag::Byte(1)));
    let click = place.get("click_event").expect("a click");
    assert_eq!(click.get("command"), Some(&text("/time foo")));

    let no_place = Mistake::new("commands.op.failed", vec![]).told("op Alex");
    assert_eq!(no_place.len(), 1);
}

#[test]
fn texts_read_in_english_for_the_log() {
    let stone = item_name("minecraft:stone", "block.minecraft.stone", "white");
    let with = vec![Tag::Int(5), stone, text("Alex")];
    let given = translated("commands.give.success.single", with);
    assert_eq!(plain(&given), "Gave 5 [stone] to Alex");
    let with = vec![text("minecraft:tea"), text("minecraft:overworld")];
    let time = translated("commands.time.no_time_marker_found", with);
    let words = "Clock minecraft:overworld has no time called minecraft:tea";
    assert_eq!(plain(&time), words);
    assert_eq!(plain(&listed(["A", "B"].map(text))), "A, B");
}

/// A text that somebody else made cannot make the log endless.
#[test]
fn texts_in_texts_end() {
    let mut deep = text("deep");
    for _ in 0..5 * DEEPEST {
        deep = joined(vec![deep]);
    }
    assert_eq!(plain(&deep), "");
}

#[test]
fn sentences_are_in_the_order_that_they_are_searched_in() {
    assert!(english::SENTENCES.is_sorted_by_key(|(key, _)| key));
}
