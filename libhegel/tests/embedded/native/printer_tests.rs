use super::*;

use alloc::format;

use rand::rngs::SmallRng;
use rand::seq::SliceRandom;
use rand::{RngExt, SeedableRng};

const M: Target = Target::Main;

fn printer(max_width: usize) -> Printer {
    Printer::new(max_width)
}

#[test]
fn plain_text_passes_through() {
    let mut p = printer(79);
    p.text(M, "hello").unwrap();
    p.text(M, " world").unwrap();
    assert_eq!(p.value().unwrap(), "hello world");
}

#[test]
fn fitting_group_renders_separators_inline() {
    let mut p = printer(20);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "3").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[1, 2, 3]");
}

#[test]
fn overflowing_group_breaks_every_breakable() {
    let mut p = printer(6);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "3").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[1,\n 2,\n 3]");
}

#[test]
fn nested_group_stays_inline_when_outer_breaks() {
    let mut p = printer(10);
    p.begin_group(M, 1, "[").unwrap();
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.end_group(M, "]").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "3,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "4").unwrap();
    p.end_group(M, "]").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[[1, 2],\n [3, 4]]");
}

#[test]
fn breakable_in_already_broken_group_breaks_immediately() {
    let mut p = printer(5);
    p.begin_group(M, 0, "").unwrap();
    p.text(M, "aaaa").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "bb").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "cc").unwrap();
    p.end_group(M, "").unwrap();
    assert_eq!(p.value().unwrap(), "aaaa\nbb\ncc");
}

#[test]
fn hard_break_applies_current_indentation() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.shift_indent(M, 4).unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "b").unwrap();
    assert_eq!(p.value().unwrap(), "a\n    b");
}

#[test]
fn call_style_layout_with_group_indent() {
    let mut p = printer(79);
    p.begin_group(M, 4, "f(").unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "x,").unwrap();
    p.end_group(M, "").unwrap();
    p.hard_break(M).unwrap();
    p.text(M, ")").unwrap();
    assert_eq!(p.value().unwrap(), "f(\n    x,\n)");
}

#[test]
fn negative_indentation_renders_no_spaces_and_recovers() {
    let mut p = printer(79);
    p.shift_indent(M, -3).unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "a").unwrap();
    p.shift_indent(M, 5).unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "b").unwrap();
    assert_eq!(p.value().unwrap(), "\na\n  b");
}

#[test]
fn exact_fit_does_not_break() {
    let mut p = printer(5);
    p.text(M, "12").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "45").unwrap();
    assert_eq!(p.value().unwrap(), "12 45");
}

#[test]
fn one_over_max_width_breaks_at_top_level() {
    let mut p = printer(4);
    p.text(M, "12").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "45").unwrap();
    assert_eq!(p.value().unwrap(), "12\n45");
}

#[test]
fn width_is_counted_in_chars_not_bytes() {
    let mut p = printer(5);
    p.text(M, "éé").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "éé").unwrap();
    assert_eq!(p.value().unwrap(), "éé éé");

    let mut p = printer(4);
    p.text(M, "éé").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "éé").unwrap();
    assert_eq!(p.value().unwrap(), "éé\néé");
}

#[test]
fn buffered_text_coalesces_after_breakable() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "b").unwrap();
    p.text(M, "c").unwrap();
    assert_eq!(p.value().unwrap(), "a bc");
}

#[test]
fn end_group_without_begin_is_an_error() {
    let mut p = printer(79);
    assert_eq!(p.end_group(M, ""), Err(PrinterError::UnbalancedGroup));
    p.begin_group(M, 0, "").unwrap();
    p.end_group(M, "").unwrap();
    assert_eq!(p.end_group(M, ""), Err(PrinterError::UnbalancedGroup));
}

#[test]
fn closing_a_group_whose_breakables_were_flushed_is_fine() {
    let mut p = printer(79);
    p.begin_group(M, 0, "").unwrap();
    p.breakable(M, " ").unwrap();
    p.hard_break(M).unwrap();
    p.end_group(M, "").unwrap();
    assert_eq!(p.value().unwrap(), " \n");
}

#[test]
fn overflow_without_remaining_breakables_is_tolerated() {
    let mut p = printer(3);
    p.text(M, "ab").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "cdefg").unwrap();
    assert_eq!(p.value().unwrap(), "ab\ncdefg");

    let mut p = printer(3);
    p.text(M, "abcdef").unwrap();
    assert_eq!(p.value().unwrap(), "abcdef");
}

#[test]
fn deq_marks_groups_without_breakables_for_breaking() {
    let mut p = printer(4);
    p.begin_group(M, 0, "").unwrap();
    p.begin_group(M, 0, "").unwrap();
    p.text(M, "aaaa").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "bb").unwrap();
    p.end_group(M, "").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "cc").unwrap();
    p.end_group(M, "").unwrap();
    assert_eq!(p.value().unwrap(), "aaaa\nbb\ncc");
}

#[test]
fn deferred_content_is_spliced_at_the_hole() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let slot = p.deferred(M).unwrap();
    p.text(M, "c").unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "abc");
}

#[test]
fn sequential_deferreds_fill_independently() {
    let mut p = printer(79);
    let first = p.deferred(M).unwrap();
    p.text(M, "-").unwrap();
    let second = p.deferred(M).unwrap();
    p.text(Target::Slot(second), "2").unwrap();
    p.text(Target::Slot(first), "1").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "1-2");
}

#[test]
fn deferreds_nest_inside_slots() {
    let mut p = printer(79);
    let outer = p.deferred(M).unwrap();
    p.text(M, "!").unwrap();
    p.text(Target::Slot(outer), "x").unwrap();
    let inner = p.deferred(Target::Slot(outer)).unwrap();
    p.text(Target::Slot(outer), "z").unwrap();
    p.text(Target::Slot(inner), "y").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "xyz!");
}

#[test]
fn opening_a_deferred_does_not_force_a_premature_break() {
    let mut inline = printer(10);
    inline.begin_group(M, 1, "[").unwrap();
    inline.text(M, "123").unwrap();
    inline.breakable(M, " ").unwrap();
    inline.text(M, "45678").unwrap();
    inline.end_group(M, "]").unwrap();

    let mut p = printer(10);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "123").unwrap();
    p.breakable(M, " ").unwrap();
    let slot = p.deferred(M).unwrap();
    p.end_group(M, "]").unwrap();
    p.text(Target::Slot(slot), "45678").unwrap();
    p.resolve().unwrap();

    assert_eq!(p.value().unwrap(), inline.value().unwrap());
}

#[test]
fn slot_dies_after_resolve() {
    let mut p = printer(79);
    let slot = p.deferred(M).unwrap();
    assert!(p.slot_is_live(slot));
    p.resolve().unwrap();
    assert!(!p.slot_is_live(slot));
    assert_eq!(p.text(Target::Slot(slot), "x"), Err(PrinterError::DeadSlot));
    assert_eq!(
        p.breakable(Target::Slot(slot), " "),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(
        p.hard_break(Target::Slot(slot)),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(
        p.begin_group(Target::Slot(slot), 0, ""),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(
        p.end_group(Target::Slot(slot), ""),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(
        p.shift_indent(Target::Slot(slot), 1),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(p.deferred(Target::Slot(slot)), Err(PrinterError::DeadSlot));
    assert_eq!(
        p.begin_speculative(Target::Slot(slot)),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(
        p.commit_speculative(Target::Slot(slot)),
        Err(PrinterError::DeadSlot)
    );
    assert_eq!(
        p.abort_speculative(Target::Slot(slot)),
        Err(PrinterError::DeadSlot)
    );
}

#[test]
fn resolve_without_outstanding_deferreds_is_an_error() {
    let mut p = printer(79);
    assert_eq!(p.resolve(), Err(PrinterError::NothingToResolve));
    p.deferred(M).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.resolve(), Err(PrinterError::NothingToResolve));
}

#[test]
fn resolve_seals_the_document_against_new_sessions() {
    let mut p = printer(79);
    let first = p.deferred(M).unwrap();
    p.text(Target::Slot(first), "a").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.deferred(M), Err(PrinterError::DeadSlot));
    assert_eq!(p.value().unwrap(), "a");
}

#[test]
fn unfilled_deferred_splices_nothing() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.deferred(M).unwrap();
    p.text(M, "b").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "ab");
}

#[test]
fn repeated_reads_reuse_one_rendering() {
    let mut p = printer(79);
    p.deferred(M).unwrap();
    p.text(M, "a").unwrap();
    p.resolve().unwrap();
    let first = p.value().unwrap().as_ptr();
    let second = p.value().unwrap().as_ptr();
    assert_eq!(first, second);
}

#[test]
fn width_change_after_a_read_lays_the_document_out_again() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "first,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "second").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[first, second]");
    p.set_max_width(10).unwrap();
    assert_eq!(p.value().unwrap(), "[first,\n second]");
}

#[test]
fn value_with_unresolved_deferred_is_an_error() {
    let mut p = printer(79);
    p.deferred(M).unwrap();
    assert_eq!(p.value(), Err(PrinterError::UnresolvedDeferred));
}

#[test]
fn value_aborts_open_main_speculations_and_seals_the_document() {
    let mut p = printer(79);
    p.text(M, "kept").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, " uncommitted").unwrap();
    assert_eq!(p.value().unwrap(), "kept");
    assert_eq!(p.text(M, "late"), Err(PrinterError::DeadSlot));
    assert_eq!(p.commit_speculative(M), Err(PrinterError::DeadSlot));
    assert_eq!(p.abort_speculative(M), Err(PrinterError::DeadSlot));
    assert_eq!(p.begin_speculative(M), Err(PrinterError::DeadSlot));
    assert_eq!(p.deferred(M), Err(PrinterError::DeadSlot));
    assert_eq!(p.value().unwrap(), "kept");
}

#[test]
fn slots_killed_by_an_aborted_speculation_reject_slot_operations() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    let slot = p.deferred(M).unwrap();
    p.abort_speculative(M).unwrap();
    let dead = Target::Slot(slot);
    assert_eq!(p.deferred(dead), Err(PrinterError::DeadSlot));
    assert_eq!(p.begin_speculative(dead), Err(PrinterError::DeadSlot));
    assert_eq!(p.commit_speculative(dead), Err(PrinterError::DeadSlot));
    assert_eq!(p.abort_speculative(dead), Err(PrinterError::DeadSlot));
}

#[test]
fn resolve_aborts_open_main_speculations_and_seals_the_document() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let slot = p.deferred(M).unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "uncommitted").unwrap();
    let nested = p.deferred(M).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "ab");
    assert_eq!(p.text(M, "late"), Err(PrinterError::DeadSlot));
    assert_eq!(
        p.text(Target::Slot(nested), "x"),
        Err(PrinterError::DeadSlot)
    );
}

#[test]
fn resolve_aborts_straggling_slot_speculations() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let slot = p.deferred(M).unwrap();
    p.text(M, "d").unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.begin_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "uncommitted").unwrap();
    let nested = p.deferred(Target::Slot(slot)).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "abd");
    assert!(!p.slot_is_live(slot));
    assert!(!p.slot_is_live(nested));
    assert_eq!(
        p.text(Target::Slot(slot), "late"),
        Err(PrinterError::DeadSlot)
    );
}

#[test]
fn committed_speculation_appears_in_output() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "b").unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "ab");
}

#[test]
fn aborted_speculation_is_dropped() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "b").unwrap();
    p.breakable(M, " ").unwrap();
    p.hard_break(M).unwrap();
    p.abort_speculative(M).unwrap();
    p.text(M, "c").unwrap();
    assert_eq!(p.value().unwrap(), "ac");
}

#[test]
fn nested_speculation_commit_then_abort_drops_both() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "b").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "c").unwrap();
    p.commit_speculative(M).unwrap();
    p.abort_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "a");
}

#[test]
fn nested_speculation_abort_then_commit_keeps_outer() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "b").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "c").unwrap();
    p.abort_speculative(M).unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "ab");
}

#[test]
fn speculation_while_recording_appends_to_the_session() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let slot = p.deferred(M).unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "c").unwrap();
    p.commit_speculative(M).unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "abc");
}

#[test]
fn speculation_on_a_slot_commits_into_the_slot() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let slot = p.deferred(M).unwrap();
    p.begin_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.commit_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "c").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "abc");
}

#[test]
fn speculation_on_a_slot_aborts_cleanly() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let slot = p.deferred(M).unwrap();
    p.begin_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.abort_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "c").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "ac");
}

#[test]
fn speculative_value_lays_out_the_innermost_region_alone() {
    let mut p = printer(10);
    p.text(M, "let x = ").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "outer ").unwrap();
    p.begin_speculative(M).unwrap();
    p.begin_group(M, 1, "[").unwrap();
    for (i, item) in ["1111", "2222", "3333"].iter().enumerate() {
        if i > 0 {
            p.text(M, ",").unwrap();
            p.breakable(M, " ").unwrap();
        }
        p.text(M, item).unwrap();
    }
    p.end_group(M, "]").unwrap();
    assert_eq!(p.speculative_value(M).unwrap(), "[1111,\n 2222,\n 3333]");
    p.commit_speculative(M).unwrap();
    assert!(p.speculative_value(M).unwrap().starts_with("outer ["));
    p.commit_speculative(M).unwrap();
    assert!(p.value().unwrap().starts_with("let x = outer ["));
}

#[test]
fn speculative_value_needs_an_open_region() {
    let mut p = printer(79);
    assert_eq!(p.speculative_value(M), Err(PrinterError::NoSpeculation));
    p.begin_speculative(M).unwrap();
    assert_eq!(p.speculative_value(M).unwrap(), "");
    p.value().unwrap();
    assert_eq!(p.speculative_value(M), Err(PrinterError::DeadSlot));
}

#[test]
fn speculative_value_reads_a_slot_region() {
    let mut p = printer(79);
    let slot = p.deferred(M).unwrap();
    let target = Target::Slot(slot);
    assert_eq!(
        p.speculative_value(target),
        Err(PrinterError::NoSpeculation)
    );
    p.begin_speculative(target).unwrap();
    p.text(target, "b").unwrap();
    assert_eq!(p.speculative_value(target).unwrap(), "b");
    p.commit_speculative(target).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.speculative_value(target), Err(PrinterError::DeadSlot));
}

#[test]
fn speculative_value_reports_a_dead_slot() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    let slot = p.deferred(M).unwrap();
    p.abort_speculative(M).unwrap();
    assert_eq!(
        p.speculative_value(Target::Slot(slot)),
        Err(PrinterError::DeadSlot)
    );
}

#[test]
fn speculative_value_includes_deferred_content_written_so_far() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    p.text(M, "rng(").unwrap();
    let slot = p.deferred(M).unwrap();
    p.text(M, ")").unwrap();
    assert_eq!(p.speculative_value(M).unwrap(), "rng()");
    p.text(Target::Slot(slot), "seen").unwrap();
    assert_eq!(p.speculative_value(M).unwrap(), "rng(seen)");
}

#[test]
fn speculative_value_rejects_a_region_closing_an_outer_group() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "1").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.speculative_value(M), Err(PrinterError::UnbalancedGroup));
}

#[test]
fn plain_text_lays_out_as_the_renderer_does() {
    let alphabet = ["", "a", " ", "é", "宽", "\n", "  x  ", "0123456789"];
    for seed in 0..300u64 {
        let mut rng = SmallRng::seed_from_u64(seed);
        let p = printer(rng.random_range(1..12));
        let cmds: Vec<Cmd> = (0..rng.random_range(0..12))
            .map(|_| Cmd::Text(alphabet[rng.random_range(0..alphabet.len())].to_string()))
            .collect();
        assert_eq!(
            plain_text(&cmds).unwrap(),
            p.render_alone(&cmds).unwrap(),
            "seed {seed}: {cmds:?}"
        );
    }
}

#[test]
fn plain_text_declines_anything_but_text() {
    let cmds = [Cmd::Text("a".to_string()), Cmd::HardBreak];
    assert_eq!(plain_text(&cmds), None);
}

#[test]
fn speculative_value_reads_plain_text_without_the_renderer() {
    let mut p = printer(3);
    p.begin_speculative(M).unwrap();
    p.text(M, "1234").unwrap();
    p.text(M, "56").unwrap();
    assert_eq!(p.speculative_value(M).unwrap(), "123456");
}

#[test]
fn nested_slot_speculation_commits_into_outer_buffer() {
    let mut p = printer(79);
    let slot = p.deferred(M).unwrap();
    p.begin_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "a").unwrap();
    p.begin_speculative(Target::Slot(slot)).unwrap();
    p.text(Target::Slot(slot), "b").unwrap();
    p.commit_speculative(Target::Slot(slot)).unwrap();
    p.commit_speculative(Target::Slot(slot)).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "ab");
}

#[test]
fn aborting_speculation_kills_deferreds_opened_inside_it() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    let slot = p.deferred(M).unwrap();
    p.abort_speculative(M).unwrap();
    assert!(!p.slot_is_live(slot));
    assert_eq!(p.text(Target::Slot(slot), "x"), Err(PrinterError::DeadSlot));
}

#[test]
fn aborting_speculation_kills_deferreds_recursively() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    let outer = p.deferred(M).unwrap();
    let inner = p.deferred(Target::Slot(outer)).unwrap();
    p.begin_speculative(Target::Slot(outer)).unwrap();
    let speculative_child = p.deferred(Target::Slot(outer)).unwrap();
    p.abort_speculative(M).unwrap();
    assert!(!p.slot_is_live(outer));
    assert!(!p.slot_is_live(inner));
    assert!(!p.slot_is_live(speculative_child));
}

#[test]
fn committing_speculation_containing_a_splice_starts_recording() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    let slot = p.deferred(M).unwrap();
    p.text(M, "y").unwrap();
    p.commit_speculative(M).unwrap();
    p.text(Target::Slot(slot), "x").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "xy");
}

#[test]
fn commit_or_abort_without_begin_is_an_error() {
    let mut p = printer(79);
    assert_eq!(p.commit_speculative(M), Err(PrinterError::NoSpeculation));
    assert_eq!(p.abort_speculative(M), Err(PrinterError::NoSpeculation));
    let slot = p.deferred(M).unwrap();
    assert_eq!(
        p.commit_speculative(Target::Slot(slot)),
        Err(PrinterError::NoSpeculation)
    );
    assert_eq!(
        p.abort_speculative(Target::Slot(slot)),
        Err(PrinterError::NoSpeculation)
    );
}

#[test]
fn resolve_surfaces_unbalanced_groups_after_the_hole() {
    let mut p = printer(79);
    p.deferred(M).unwrap();
    p.end_group(M, "").unwrap();
    assert_eq!(p.resolve(), Err(PrinterError::UnbalancedGroup));
}

#[test]
fn resolve_surfaces_unbalanced_groups_in_slot_content() {
    let mut p = printer(79);
    let slot = p.deferred(M).unwrap();
    p.end_group(Target::Slot(slot), "").unwrap();
    assert_eq!(p.resolve(), Err(PrinterError::UnbalancedGroup));
    assert_eq!(p.value(), Err(PrinterError::UnbalancedGroup));
}

#[test]
fn slot_content_may_close_groups_opened_before_the_hole() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    let slot = p.deferred(M).unwrap();
    p.end_group(Target::Slot(slot), "]").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "[1]");
}

#[test]
fn commit_of_unbalanced_speculation_into_main_errors_atomically() {
    let mut p = printer(79);
    p.text(M, "x").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "junk").unwrap();
    p.end_group(M, ")").unwrap();
    assert_eq!(p.commit_speculative(M), Err(PrinterError::UnbalancedGroup));
    p.abort_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "x");
}

#[test]
fn speculation_may_close_groups_opened_outside_it() {
    let mut p = printer(79);
    p.begin_group(M, 0, "(").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "x").unwrap();
    p.end_group(M, ")").unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "(x)");
}

#[test]
fn nested_speculation_commits_are_not_validated_until_the_outer_commit() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    p.begin_speculative(M).unwrap();
    p.end_group(M, ")").unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.commit_speculative(M), Err(PrinterError::UnbalancedGroup));
    p.abort_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "");
}

#[test]
fn value_can_be_read_repeatedly_but_seals_against_writes() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    assert_eq!(p.value().unwrap(), "a");
    assert_eq!(p.value().unwrap(), "a");
    assert_eq!(p.text(M, "b"), Err(PrinterError::DeadSlot));
    assert_eq!(p.value().unwrap(), "a");
}

// gofmt-style layout: opening brace followed by a breakable, a trailing
// if_break comma, and a breakable before the close, so the broken form puts
// every element on its own line with a trailing comma and the close brace at
// the outer indentation, while the flat form stays `{1, 2, 3}`.
fn gofmt_list(p: &mut Printer, elements: &[&str]) {
    p.begin_group(M, 0, "{").unwrap();
    p.shift_indent(M, 4).unwrap();
    for (i, e) in elements.iter().enumerate() {
        if i == 0 {
            p.breakable(M, "").unwrap();
        } else {
            p.text(M, ",").unwrap();
            p.breakable(M, " ").unwrap();
        }
        p.text(M, e).unwrap();
    }
    p.shift_indent(M, -4).unwrap();
    if !elements.is_empty() {
        p.if_break(M, ",").unwrap();
        p.breakable(M, "").unwrap();
    }
    p.end_group(M, "}").unwrap();
}

#[test]
fn if_break_renders_nothing_in_a_fitting_group() {
    let mut p = printer(79);
    gofmt_list(&mut p, &["1", "2", "3"]);
    assert_eq!(p.value().unwrap(), "{1, 2, 3}");
}

#[test]
fn if_break_emits_its_text_when_the_group_breaks_by_width() {
    let mut p = printer(6);
    gofmt_list(&mut p, &["1", "2", "3"]);
    assert_eq!(p.value().unwrap(), "{\n    1,\n    2,\n    3,\n}");
}

#[test]
fn if_break_emits_immediately_in_an_already_broken_group() {
    let mut p = printer(4);
    p.begin_group(M, 0, "{").unwrap();
    p.text(M, "aaaaaa").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "b").unwrap();
    p.if_break(M, ",").unwrap();
    p.breakable(M, "").unwrap();
    p.end_group(M, "}").unwrap();
    assert_eq!(p.value().unwrap(), "{aaaaaa\nb,\n}");
}

#[test]
fn if_break_does_not_count_toward_width() {
    let mut p = printer(9);
    gofmt_list(&mut p, &["1", "2", "3"]);
    assert_eq!(p.value().unwrap(), "{1, 2, 3}");
}

#[test]
fn if_break_in_a_comment_forced_group_emits_before_the_close_break() {
    let mut p = printer(79);
    p.begin_group(M, 0, "{").unwrap();
    p.shift_indent(M, 4).unwrap();
    p.breakable(M, "").unwrap();
    p.text(M, "1").unwrap();
    p.comment(M, " // c").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.shift_indent(M, -4).unwrap();
    p.if_break(M, ",").unwrap();
    p.breakable(M, "").unwrap();
    p.end_group(M, "}").unwrap();
    assert_eq!(p.value().unwrap(), "{\n    1, // c\n    2,\n}");
}

#[test]
fn comment_forced_close_break_is_not_doubled_after_an_explicit_breakable() {
    let mut p = printer(79);
    p.begin_group(M, 0, "{").unwrap();
    p.shift_indent(M, 4).unwrap();
    p.breakable(M, "").unwrap();
    p.text(M, "1").unwrap();
    p.comment(M, " // c").unwrap();
    p.shift_indent(M, -4).unwrap();
    p.if_break(M, ",").unwrap();
    p.breakable(M, "").unwrap();
    p.end_group(M, "}").unwrap();
    assert_eq!(p.value().unwrap(), "{\n    1, // c\n}");
}

#[test]
fn comment_is_emitted_at_the_end_of_its_line() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.comment(M, "  // c").unwrap();
    p.text(M, "b").unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "d").unwrap();
    assert_eq!(p.value().unwrap(), "ab  // c\nd");
}

#[test]
fn comment_at_end_of_document_appears_without_a_newline() {
    let mut p = printer(79);
    p.text(M, "x").unwrap();
    p.comment(M, "  // c").unwrap();
    assert_eq!(p.value().unwrap(), "x  // c");
}

#[test]
fn comment_forces_every_open_group_to_break() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.comment(M, "  // or any other generated value").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "3").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(
        p.value().unwrap(),
        "[1,\n 2,  // or any other generated value\n 3\n]"
    );
}

#[test]
fn comment_breaks_earlier_breakables_of_its_groups() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "3").unwrap();
    p.comment(M, "  // c").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[1,\n 2,\n 3  // c\n]");
}

#[test]
fn comment_does_not_break_groups_opened_after_it() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.comment(M, "  // c").unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.begin_group(M, 1, "(").unwrap();
    p.text(M, "2,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "3").unwrap();
    p.end_group(M, ")").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[1,  // c\n (2, 3)\n]");
}

#[test]
fn nested_comment_forced_groups_each_break_before_their_close() {
    let mut p = printer(79);
    p.begin_group(M, 1, "(").unwrap();
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.comment(M, "  // c").unwrap();
    p.end_group(M, "]").unwrap();
    p.text(M, ",").unwrap();
    p.end_group(M, ")").unwrap();
    assert_eq!(p.value().unwrap(), "([1  // c\n ],\n)");
}

#[test]
fn comment_break_trims_leading_whitespace_from_the_close_text() {
    let mut p = printer(79);
    p.begin_group(M, 4, "S {").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "a: 1").unwrap();
    p.comment(M, "  // c").unwrap();
    p.end_group(M, " }").unwrap();
    assert_eq!(p.value().unwrap(), "S {\n    a: 1  // c\n}");
}

#[test]
fn comment_outside_any_group_does_not_poison_later_breakables() {
    let mut p = printer(20);
    p.text(M, "a").unwrap();
    p.comment(M, "  // c").unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "1").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    assert_eq!(p.value().unwrap(), "a  // c\n1 2");
}

#[test]
fn comment_does_not_count_toward_width() {
    let mut p = printer(10);
    p.text(M, "12").unwrap();
    p.comment(M, "  // aaaaaaaaaaaaaaaaaaaaaaaaaa").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "45").unwrap();
    assert_eq!(p.value().unwrap(), "12 45  // aaaaaaaaaaaaaaaaaaaaaaaaaa");
}

#[test]
fn comment_before_a_width_forced_break_stays_on_its_own_line() {
    let mut p = printer(2);
    p.text(M, "12").unwrap();
    p.comment(M, " // c").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "45").unwrap();
    assert_eq!(p.value().unwrap(), "12 // c\n45");
}

#[test]
fn comment_after_a_buffered_breakable_attaches_to_the_later_line() {
    let mut p = printer(4);
    p.text(M, "ab").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "cd").unwrap();
    p.comment(M, " // c").unwrap();
    p.text(M, "ef").unwrap();
    assert_eq!(p.value().unwrap(), "ab\ncdef // c");
}

#[test]
fn multiple_comments_on_one_line_concatenate_in_order() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.comment(M, "  // one").unwrap();
    p.comment(M, "  // two").unwrap();
    p.hard_break(M).unwrap();
    assert_eq!(p.value().unwrap(), "a  // one  // two\n");
}

#[test]
fn comment_in_an_aborted_speculation_is_dropped() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.begin_speculative(M).unwrap();
    p.comment(M, "  // c").unwrap();
    p.abort_speculative(M).unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[1, 2]");
}

#[test]
fn comment_in_a_committed_speculation_takes_effect() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.begin_speculative(M).unwrap();
    p.comment(M, "  // c").unwrap();
    p.commit_speculative(M).unwrap();
    p.text(M, ",").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "2").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "[1,  // c\n 2\n]");
}

#[test]
fn comment_inside_a_deferred_slot_breaks_the_groups_open_at_the_hole() {
    let mut p = printer(79);
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1,").unwrap();
    p.breakable(M, " ").unwrap();
    let slot = p.deferred(M).unwrap();
    p.end_group(M, "]").unwrap();
    p.text(Target::Slot(slot), "2").unwrap();
    p.comment(Target::Slot(slot), "  // c").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "[1,\n 2  // c\n]");
}

#[test]
fn comment_on_a_dead_slot_is_an_error() {
    let mut p = printer(79);
    let slot = p.deferred(M).unwrap();
    p.resolve().unwrap();
    assert_eq!(
        p.comment(Target::Slot(slot), "  // c"),
        Err(PrinterError::DeadSlot)
    );
}

#[test]
fn errors_have_readable_messages() {
    assert_eq!(
        PrinterError::DeadSlot.to_string(),
        "print region used after its printing session ended"
    );
    assert_eq!(
        PrinterError::UnbalancedGroup.to_string(),
        "end_group without a matching begin_group"
    );
    assert_eq!(
        PrinterError::NoSpeculation.to_string(),
        "commit, abort or read without an open speculative region"
    );
    assert_eq!(
        PrinterError::UnresolvedDeferred.to_string(),
        "printer has unresolved deferred slots"
    );
    assert_eq!(
        PrinterError::NothingToResolve.to_string(),
        "resolve called with no outstanding deferred slots"
    );
    assert_eq!(
        PrinterError::WidthFixed.to_string(),
        "max_width cannot change once part of the document is taken"
    );
}

#[test]
fn note_emits_whole_lines() {
    let mut p = printer(79);
    p.note(M, "hello", None).unwrap();
    assert_eq!(p.value().unwrap(), "hello\n");
}

#[test]
fn note_splits_embedded_newlines_into_hard_breaks() {
    let mut p = printer(5);
    p.note(M, "aaaaaaaa\nbb", None).unwrap();
    p.note(M, "", None).unwrap();
    assert_eq!(p.value().unwrap(), "aaaaaaaa\nbb\n\n");
}

#[test]
fn note_respects_indentation_and_recording() {
    let mut p = printer(79);
    p.shift_indent(M, 2).unwrap();
    let slot = p.deferred(M).unwrap();
    p.note(M, "after", None).unwrap();
    p.text(Target::Slot(slot), "x").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "xafter\n  ");
}

#[test]
fn note_during_a_speculation_is_held_until_the_commit() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    p.text(M, "let x = ").unwrap();
    p.note(M, "from inside", None).unwrap();
    p.text(M, "5;").unwrap();
    p.hard_break(M).unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "let x = 5;\nfrom inside\n");
}

#[test]
fn note_during_a_speculation_survives_its_abort() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    p.text(M, "let x = ").unwrap();
    p.note(M, "from inside", None).unwrap();
    p.abort_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "from inside\n");
}

#[test]
fn held_notes_wait_for_the_outermost_speculation() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    p.text(M, "let x = [").unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "1").unwrap();
    p.note(M, "first", None).unwrap();
    p.abort_speculative(M).unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "2").unwrap();
    p.note(M, "second", None).unwrap();
    p.commit_speculative(M).unwrap();
    p.text(M, "];").unwrap();
    p.hard_break(M).unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "let x = [2];\nfirst\nsecond\n");
}

#[test]
fn held_notes_are_per_target() {
    let mut p = printer(79);
    let slot = p.deferred(M).unwrap();
    let s = Target::Slot(slot);
    p.begin_speculative(s).unwrap();
    p.text(s, "a").unwrap();
    p.note(s, "in slot", None).unwrap();
    p.note(M, "on main", None).unwrap();
    p.commit_speculative(s).unwrap();
    p.begin_speculative(s).unwrap();
    p.note(s, "aborted attempt", None).unwrap();
    p.abort_speculative(s).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "ain slot\naborted attempt\non main\n");
}

#[test]
fn note_on_a_slot_killed_by_an_aborted_speculation_errors() {
    let mut p = printer(79);
    p.begin_speculative(M).unwrap();
    let slot = p.deferred(M).unwrap();
    p.abort_speculative(M).unwrap();
    assert_eq!(
        p.note(Target::Slot(slot), "late", None),
        Err(PrinterError::DeadSlot)
    );
    p.note(M, "still live", None).unwrap();
    assert_eq!(p.value().unwrap(), "still live\n");
}

#[test]
fn held_notes_die_when_the_document_is_sealed() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.begin_speculative(M).unwrap();
    p.note(M, "never lands", None).unwrap();
    assert_eq!(p.value().unwrap(), "a");
    assert_eq!(p.note(M, "late", None), Err(PrinterError::DeadSlot));
}

#[derive(Debug, Clone)]
enum Op {
    Text(String),
    Breakable(String),
    HardBreak,
    BeginGroup { indent: usize, open: String },
    EndGroup { close: String },
    ShiftIndent(isize),
    Comment(String),
}

fn apply(p: &mut Printer, target: Target, op: &Op) {
    match op {
        Op::Text(s) => p.text(target, s).unwrap(),
        Op::Breakable(sep) => p.breakable(target, sep).unwrap(),
        Op::HardBreak => p.hard_break(target).unwrap(),
        Op::BeginGroup { indent, open } => p.begin_group(target, *indent, open).unwrap(),
        Op::EndGroup { close } => p.end_group(target, close).unwrap(),
        Op::ShiftIndent(delta) => p.shift_indent(target, *delta).unwrap(),
        Op::Comment(s) => p.comment(target, s).unwrap(),
    }
}

fn random_text(rng: &mut SmallRng) -> String {
    let alphabet = ['a', 'b', 'x', 'é'];
    let len = rng.random_range(1..6);
    (0..len)
        .map(|_| alphabet[rng.random_range(0..alphabet.len())])
        .collect()
}

fn random_program(rng: &mut SmallRng) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut open = 0usize;
    let mut comments = 0usize;
    for _ in 0..rng.random_range(1..60) {
        ops.push(match rng.random_range(0..9) {
            0..=2 => Op::Text(random_text(rng)),
            3..=4 => Op::Breakable([" ", ", ", ""][rng.random_range(0..3)].to_string()),
            5 => Op::HardBreak,
            6 => {
                if open > 0 && rng.random_bool(0.5) {
                    open -= 1;
                    Op::EndGroup {
                        close: ["", "]", ")"][rng.random_range(0..3)].to_string(),
                    }
                } else {
                    open += 1;
                    Op::BeginGroup {
                        indent: rng.random_range(0..3),
                        open: ["", "[", "("][rng.random_range(0..3)].to_string(),
                    }
                }
            }
            7 => Op::ShiftIndent(rng.random_range(-2i64..4) as isize),
            _ => {
                comments += 1;
                Op::Comment(format!(" ©{comments}"))
            }
        });
    }
    for _ in 0..open {
        ops.push(Op::EndGroup {
            close: String::new(),
        });
    }
    ops
}

fn maybe_insert_aborted_junk(p: &mut Printer, rng: &mut SmallRng) {
    if !rng.random_bool(0.1) {
        return;
    }
    p.begin_speculative(M).unwrap();
    for _ in 0..rng.random_range(1..4) {
        match rng.random_range(0..5) {
            0 => p.text(M, &random_text(rng)).unwrap(),
            1 => p.breakable(M, " ").unwrap(),
            2 => p.hard_break(M).unwrap(),
            3 => p.comment(M, " ©junk").unwrap(),
            _ => {
                p.deferred(M).unwrap();
            }
        }
    }
    p.abort_speculative(M).unwrap();
}

#[test]
fn deferred_and_speculative_printing_matches_inline() {
    for seed in 0..200u64 {
        let mut rng = SmallRng::seed_from_u64(seed);
        let max_width = rng.random_range(1..40);
        let ops = random_program(&mut rng);

        let mut model = printer(max_width);
        for op in &ops {
            apply(&mut model, M, op);
        }

        let mut subject = printer(max_width);
        let mut chunks: Vec<(SlotId, Vec<Op>)> = Vec::new();
        let mut i = 0;
        while i < ops.len() {
            maybe_insert_aborted_junk(&mut subject, &mut rng);
            let roll = rng.random_range(0..10);
            if roll < 2 {
                let len = rng.random_range(1..=(ops.len() - i).min(5));
                let slot = subject.deferred(M).unwrap();
                chunks.push((slot, ops[i..i + len].to_vec()));
                i += len;
            } else if roll < 4 {
                let len = rng.random_range(1..=(ops.len() - i).min(5));
                subject.begin_speculative(M).unwrap();
                for op in &ops[i..i + len] {
                    apply(&mut subject, M, op);
                }
                subject.commit_speculative(M).unwrap();
                i += len;
            } else {
                apply(&mut subject, M, &ops[i]);
                i += 1;
            }
        }
        chunks.shuffle(&mut rng);
        for (slot, chunk) in &chunks {
            for op in chunk {
                apply(&mut subject, Target::Slot(*slot), op);
            }
        }
        if !chunks.is_empty() {
            subject.resolve().unwrap();
        }

        assert_eq!(
            subject.value().unwrap(),
            model.value().unwrap(),
            "seed {seed}"
        );
    }
}

#[test]
fn comments_always_terminate_their_line_and_appear_exactly_once() {
    for seed in 0..200u64 {
        let mut rng = SmallRng::seed_from_u64(seed + 1000);
        let max_width = rng.random_range(1..40);
        let ops = random_program(&mut rng);
        let comments = ops.iter().filter(|op| matches!(op, Op::Comment(_))).count();

        let mut p = printer(max_width);
        for op in &ops {
            apply(&mut p, M, op);
        }
        let output = p.value().unwrap().to_string();

        assert_eq!(
            output.matches('©').count(),
            comments,
            "seed {seed}: every comment should appear exactly once\n{output}"
        );
        for line in output.lines() {
            if let Some(position) = line.find('©') {
                assert!(
                    line[position..]
                        .chars()
                        .all(|c| c == '©' || c == ' ' || c.is_ascii_digit()),
                    "seed {seed}: comment must be the last thing on its line: {line:?}"
                );
            }
        }
    }
}

/// Two printers fed the same commands. A slot is a pair of ids, one per
/// printer: the printers may reclaim different slots and reuse their
/// storage, so their ids differ.
struct Twin {
    first: Printer,
    second: Printer,
}

type Pair = (SlotId, SlotId);

#[derive(Clone, Copy)]
enum At {
    Main,
    Slot(Pair),
}

impl At {
    fn targets(self) -> (Target, Target) {
        match self {
            At::Main => (M, M),
            At::Slot((a, b)) => (Target::Slot(a), Target::Slot(b)),
        }
    }
}

impl Twin {
    fn on<R: PartialEq + core::fmt::Debug>(
        &mut self,
        at: At,
        f: impl Fn(&mut Printer, Target) -> R,
    ) -> R {
        let (a, b) = at.targets();
        let ra = f(&mut self.first, a);
        let rb = f(&mut self.second, b);
        assert_eq!(ra, rb);
        ra
    }

    fn open(&mut self, at: At, f: impl Fn(&mut Printer, Target) -> SlotId) -> Pair {
        let (a, b) = at.targets();
        (f(&mut self.first, a), f(&mut self.second, b))
    }

    fn release(&mut self, slot: Pair) {
        self.first.release(slot.0);
    }

    fn both<R: PartialEq + core::fmt::Debug>(
        &mut self,
        at: At,
        f: impl Fn(&mut Printer, Target) -> R,
    ) {
        self.on(at, f);
    }

    fn release_both(&mut self, slot: Pair) {
        self.first.release(slot.0);
        self.second.release(slot.1);
    }

    fn open_both(
        &mut self,
        at: At,
        f: impl Fn(&mut Printer, Target) -> Result<SlotId, PrinterError>,
    ) -> Option<Pair> {
        let (a, b) = at.targets();
        match (f(&mut self.first, a), f(&mut self.second, b)) {
            (Ok(a), Ok(b)) => Some((a, b)),
            (a, b) => {
                assert_eq!(a.err(), b.err());
                None
            }
        }
    }

    fn assert_same_line_start(&self, at: At) {
        let (a, b) = at.targets();
        assert_eq!(self.first.at_line_start(a), self.second.at_line_start(b));
    }
}

fn open_blank_slots(twin: &mut Twin, rng: &mut SmallRng, parent: At, held: &mut Vec<Pair>) {
    for _ in 0..rng.random_range(1..40) {
        let outer = if rng.random_bool(0.5) {
            twin.open(parent, |p, t| p.deferred(t).unwrap())
        } else {
            twin.open(parent, |p, t| p.block(t, 2).unwrap())
        };
        let inner = twin.open(At::Slot(outer), |p, t| p.block(t, 2).unwrap());
        let mut handles = [outer, inner];
        handles.shuffle(rng);
        for slot in handles {
            if rng.random_bool(0.7) {
                twin.release(slot);
            } else {
                held.push(slot);
            }
        }
    }
}

#[test]
fn releasing_slot_handles_never_changes_the_document() {
    for seed in 0..200u64 {
        let mut rng = SmallRng::seed_from_u64(seed + 2000);
        let max_width = rng.random_range(1..40);
        let ops = random_program(&mut rng);

        let mut model = printer(max_width);
        for op in &ops {
            apply(&mut model, M, op);
        }

        let mut twin = Twin {
            first: printer(max_width),
            second: printer(max_width),
        };
        let mut chunks: Vec<(Pair, Vec<Op>)> = Vec::new();
        let mut held: Vec<Pair> = Vec::new();
        let mut i = 0;
        while i < ops.len() {
            if rng.random_bool(0.3) {
                let parent = match chunks.last() {
                    Some((slot, _)) if rng.random_bool(0.3) => At::Slot(*slot),
                    _ => At::Main,
                };
                open_blank_slots(&mut twin, &mut rng, parent, &mut held);
            }
            if !held.is_empty() && rng.random_bool(0.3) {
                let slot = held.swap_remove(rng.random_range(0..held.len()));
                twin.release(slot);
            }
            if rng.random_bool(0.2) {
                let len = rng.random_range(1..=(ops.len() - i).min(5));
                let slot = twin.open(At::Main, |p, t| p.deferred(t).unwrap());
                chunks.push((slot, ops[i..i + len].to_vec()));
                i += len;
            } else {
                twin.on(At::Main, |p, t| apply(p, t, &ops[i]));
                i += 1;
            }
            twin.assert_same_line_start(At::Main);
            for (slot, _) in &chunks {
                twin.assert_same_line_start(At::Slot(*slot));
            }
        }
        chunks.shuffle(&mut rng);
        for (slot, chunk) in &chunks {
            for op in chunk {
                twin.on(At::Slot(*slot), |p, t| apply(p, t, op));
            }
            twin.release(*slot);
        }
        for slot in held {
            twin.release(slot);
        }
        twin.on(At::Main, |p, _| p.resolve().is_ok());
        let value = twin.on(At::Main, |p, _| p.value().unwrap().to_string());
        assert_eq!(value, model.value().unwrap(), "seed {seed}");
    }
}

/// A region of the document a [`Twin`] is printing to, with the number of
/// handles the test holds on it.
struct Region {
    at: At,
    holders: usize,
}

fn random_op(twin: &mut Twin, rng: &mut SmallRng, at: At) {
    match rng.random_range(0..14) {
        0..=2 => {
            let s = random_text(rng);
            twin.both(at, |p, t| p.text(t, &s));
        }
        3..=4 => {
            let sep = [" ", ", ", ""][rng.random_range(0..3)];
            twin.both(at, |p, t| p.breakable(t, sep));
        }
        5 => {
            let s = [",", ""][rng.random_range(0..2)];
            twin.both(at, |p, t| p.if_break(t, s));
        }
        6..=7 => {
            twin.both(at, |p, t| p.hard_break(t));
        }
        8 => {
            let indent = rng.random_range(0..3);
            let open = ["", "[", "("][rng.random_range(0..3)];
            twin.both(at, |p, t| p.begin_group(t, indent, open));
        }
        9 => {
            let close = ["", "]", ")"][rng.random_range(0..3)];
            twin.both(at, |p, t| p.end_group(t, close));
        }
        10 => {
            let delta = rng.random_range(-2i64..4) as isize;
            twin.both(at, |p, t| p.shift_indent(t, delta));
        }
        11 => {
            twin.both(at, |p, t| p.comment(t, " ©"));
        }
        12 => {
            let s = ["> ", ""][rng.random_range(0..2)];
            twin.both(at, |p, t| p.line_prefix(t, s));
        }
        _ => {
            let text = ["a", "bb\nc", "", "\n"][rng.random_range(0..4)];
            let prefix = [None, Some("> ")][rng.random_range(0..2)];
            twin.both(at, |p, t| p.note(t, text, prefix));
        }
    }
}

fn take_final(twin: &mut Twin, taken: &mut String) {
    taken.push_str(&twin.first.take_final().unwrap());
}

#[test]
fn reading_the_final_prefix_piecewise_matches_the_whole_document() {
    for seed in 0..20_000u64 {
        let mut rng = SmallRng::seed_from_u64(seed + 3000);
        let max_width = rng.random_range(1..40);
        let mut twin = Twin {
            first: printer(max_width),
            second: printer(max_width),
        };
        let mut taken = String::new();
        let mut regions = vec![Region {
            at: At::Main,
            holders: 1,
        }];
        for _ in 0..rng.random_range(1..150) {
            let i = rng.random_range(0..regions.len());
            let at = regions[i].at;
            match (rng.random_range(0..20), at) {
                (0..=7, _) => random_op(&mut twin, &mut rng, at),
                (8, _) => {
                    twin.both(at, |p, t| p.begin_speculative(t));
                }
                (9, _) => {
                    twin.both(at, |p, t| p.commit_speculative(t));
                }
                (10, _) => {
                    twin.both(at, |p, t| p.abort_speculative(t));
                }
                (11, _) => {
                    let indent = [0, 0, 2, 10][rng.random_range(0..4)];
                    if let Some(slot) = twin.open_both(at, |p, t| p.block(t, indent)) {
                        regions.push(Region {
                            at: At::Slot(slot),
                            holders: 1,
                        });
                    }
                }
                (12, At::Slot(slot)) => {
                    twin.first.retain(slot.0);
                    twin.second.retain(slot.1);
                    regions[i].holders += 1;
                }
                (13..=14, At::Slot(slot)) => {
                    twin.release_both(slot);
                    regions[i].holders -= 1;
                    if regions[i].holders == 0 {
                        regions.swap_remove(i);
                    }
                }
                (15, _) => {
                    for _ in 0..rng.random_range(1..40) {
                        let indent = rng.random_range(0..3);
                        if let Some(slot) = twin.open_both(at, |p, t| p.block(t, indent)) {
                            twin.release_both(slot);
                        }
                    }
                }
                (16, _) => {
                    let width = rng.random_range(1..40);
                    match twin.first.set_max_width(width) {
                        Ok(()) => twin.second.set_max_width(width).unwrap(),
                        Err(e) => assert_eq!(e, PrinterError::WidthFixed, "seed {seed}"),
                    }
                }
                _ => take_final(&mut twin, &mut taken),
            }
            for region in &regions {
                twin.assert_same_line_start(region.at);
            }
        }
        regions.shuffle(&mut rng);
        for region in regions {
            if let At::Slot(slot) = region.at {
                for _ in 0..region.holders {
                    twin.release_both(slot);
                    take_final(&mut twin, &mut taken);
                }
            }
        }
        take_final(&mut twin, &mut taken);
        let piecewise = twin.first.take_rest().map(|rest| taken + &rest);
        let whole = match twin.second.resolve() {
            Ok(()) | Err(PrinterError::NothingToResolve) => twin.second.value().map(str::to_string),
            Err(e) => Err(e),
        };
        assert_eq!(piecewise, whole, "seed {seed}");
    }
}

#[test]
fn a_block_shifts_the_width_of_a_line_without_content_only_while_it_lasts() {
    let mut p = printer(20);
    let b = Target::Slot(p.block(M, 10).unwrap());
    p.text(b, "x").unwrap();
    p.hard_break(b).unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "aaaaaaaaaa").unwrap();
    p.hard_break(M).unwrap();
    let b = Target::Slot(p.block(M, 10).unwrap());
    p.begin_group(b, 0, "").unwrap();
    p.breakable(b, " ").unwrap();
    p.text(b, "aaaaaaaaaa").unwrap();
    p.end_group(b, "").unwrap();
    p.hard_break(b).unwrap();
    p.resolve().unwrap();
    assert_eq!(
        p.value().unwrap(),
        "          x\n aaaaaaaaaa\n          \n          aaaaaaaaaa\n"
    );
}

#[test]
fn the_width_is_fixed_once_part_of_the_document_is_taken() {
    let mut p = printer(79);
    p.set_max_width(5).unwrap();
    p.set_max_width(79).unwrap();
    p.shift_indent(M, 2).unwrap();
    assert_eq!(p.take_final().unwrap(), "");
    p.set_max_width(40).unwrap();
    p.begin_group(M, 0, "").unwrap();
    p.text(M, "aaaa").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "bbbb").unwrap();
    p.end_group(M, "").unwrap();
    p.hard_break(M).unwrap();
    assert_eq!(p.take_final().unwrap(), "aaaa bbbb\n");
    assert_eq!(p.set_max_width(5), Err(PrinterError::WidthFixed));
    p.set_max_width(40).unwrap();
    assert_eq!(p.max_width(), 40);
}

#[test]
fn the_final_prefix_resumes_past_slots_reclaimed_under_the_scan() {
    let mut p = printer(79);
    let outer = p.deferred(M).unwrap();
    let inner = p.deferred(Target::Slot(outer)).unwrap();
    p.note(M, "after", None).unwrap();
    p.release(outer);
    assert_eq!(p.take_final().unwrap(), "");
    p.release(inner);
    assert_eq!(live_slots(&p), 0);
    assert_eq!(p.take_final().unwrap(), "after\n");
}

#[test]
fn reading_the_final_prefix_often_stays_linear() {
    let mut p = printer(79);
    p.begin_group(M, 0, "").unwrap();
    for _ in 0..100_000 {
        p.note(M, "x", None).unwrap();
        assert_eq!(p.take_final().unwrap(), "");
    }
    p.end_group(M, "").unwrap();
    p.hard_break(M).unwrap();
    assert_eq!(p.take_final().unwrap().len(), 200_001);
}

#[test]
fn the_final_prefix_stops_at_a_slot_still_held() {
    let mut p = printer(79);
    p.note(M, "first", None).unwrap();
    let held = p.deferred(M).unwrap();
    p.note(M, "after", None).unwrap();
    assert_eq!(p.take_final().unwrap(), "first\n");
    assert_eq!(p.take_final().unwrap(), "");
    p.note(Target::Slot(held), "inside", None).unwrap();
    p.release(held);
    assert_eq!(p.take_final().unwrap(), "inside\nafter\n");
    assert_eq!(live_slots(&p), 0);
    assert!(p.main.is_empty());
}

#[test]
fn the_final_prefix_ends_outside_every_group() {
    let mut p = printer(79);
    p.begin_group(M, 2, "[").unwrap();
    p.text(M, "a").unwrap();
    p.hard_break(M).unwrap();
    assert_eq!(p.take_final().unwrap(), "");
    p.end_group(M, "]").unwrap();
    p.hard_break(M).unwrap();
    assert_eq!(p.take_final().unwrap(), "[a\n  ]\n");
}

#[test]
fn indentation_carries_over_a_taken_prefix() {
    let mut p = printer(79);
    p.shift_indent(M, 4).unwrap();
    p.note(M, "a", None).unwrap();
    assert_eq!(p.take_final().unwrap(), "a\n");
    p.note(M, "b", None).unwrap();
    assert_eq!(p.take_rest().unwrap(), "    b\n    ");
    assert_eq!(p.take_final().unwrap(), "");
}

fn live_slots(p: &Printer) -> usize {
    p.slots.entries.iter().filter(|e| e.slot.is_some()).count()
}

#[test]
fn released_blank_slots_are_reclaimed() {
    let mut p = printer(79);
    for _ in 0..100_000 {
        let clone = p.deferred(M).unwrap();
        let block = p.block(Target::Slot(clone), 2).unwrap();
        p.release(clone);
        p.release(block);
    }
    assert_eq!(live_slots(&p), 0);
    assert!(p.slots.entries.len() <= 2, "{}", p.slots.entries.len());
    assert!(p.main.len() <= MIN_SWEEP_THRESHOLD, "{}", p.main.len());
}

#[test]
fn a_released_slot_with_content_is_kept() {
    let mut p = printer(79);
    let clone = p.deferred(M).unwrap();
    p.note(Target::Slot(clone), "kept", None).unwrap();
    p.release(clone);
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "kept\n");
}

#[test]
fn a_slot_is_kept_while_any_holder_remains() {
    let mut p = printer(79);
    let clone = p.deferred(M).unwrap();
    p.retain(clone);
    p.release(clone);
    p.note(Target::Slot(clone), "late", None).unwrap();
    p.release(clone);
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "late\n");
}

#[test]
fn a_speculation_left_open_by_the_last_holder_is_aborted() {
    let mut p = printer(79);
    let clone = p.deferred(M).unwrap();
    let c = Target::Slot(clone);
    p.begin_speculative(c).unwrap();
    p.text(c, "let x = ").unwrap();
    let inner = p.deferred(c).unwrap();
    p.release(clone);
    p.release(inner);
    assert_eq!(live_slots(&p), 0);
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "");
}

#[test]
fn notes_held_by_an_abandoned_speculation_are_kept() {
    let mut p = printer(79);
    let clone = p.deferred(M).unwrap();
    let c = Target::Slot(clone);
    p.begin_speculative(c).unwrap();
    p.text(c, "let x = ").unwrap();
    p.note(c, "held", None).unwrap();
    p.release(clone);
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "held\n");
}

#[test]
fn a_reclaimed_slot_id_is_dead_even_when_its_storage_is_reused() {
    let mut p = printer(79);
    let first = p.deferred(M).unwrap();
    p.release(first);
    let second = p.deferred(M).unwrap();
    assert!(!p.slot_is_live(first));
    assert!(p.slot_is_live(second));
    assert_eq!(
        p.note(Target::Slot(first), "x", None),
        Err(PrinterError::DeadSlot)
    );
}

#[test]
fn block_indents_every_line_and_ends_with_the_block() {
    let mut p = printer(79);
    p.note(M, "head {", None).unwrap();
    let block = p.block(M, 2).unwrap();
    let b = Target::Slot(block);
    p.note(b, "x", None).unwrap();
    let nested = Target::Slot(p.block(b, 2).unwrap());
    p.note(nested, "y", None).unwrap();
    p.note(b, "z", None).unwrap();
    p.note(M, "}", None).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "head {\n  x\n    y\n  z\n}\n");
}

#[test]
fn block_indentation_pads_continuation_lines_of_broken_groups() {
    let mut p = printer(10);
    let b = Target::Slot(p.block(M, 2).unwrap());
    p.begin_group(b, 1, "[").unwrap();
    p.text(b, "aaaa,").unwrap();
    p.breakable(b, " ").unwrap();
    p.text(b, "bbbb").unwrap();
    p.end_group(b, "]").unwrap();
    p.hard_break(b).unwrap();
    p.text(M, "after").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "  [aaaa,\n   bbbb]\nafter");
}

#[test]
fn block_opened_mid_line_continues_the_line() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    let b = Target::Slot(p.block(M, 2).unwrap());
    assert!(!p.at_line_start(b));
    p.text(b, "b").unwrap();
    p.hard_break(b).unwrap();
    p.text(b, "c").unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "ab\n  c");
}

#[test]
fn line_prefix_precedes_block_and_break_indentation() {
    let mut p = printer(79);
    p.line_prefix(M, "> ").unwrap();
    p.text(M, "a").unwrap();
    p.hard_break(M).unwrap();
    let b = Target::Slot(p.block(M, 2).unwrap());
    p.shift_indent(b, 3).unwrap();
    p.line_prefix(b, "> ").unwrap();
    p.text(b, "x").unwrap();
    p.hard_break(b).unwrap();
    p.line_prefix(b, "> ").unwrap();
    p.text(b, "y").unwrap();
    p.shift_indent(b, -3).unwrap();
    p.hard_break(b).unwrap();
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "> a\n>   x\n>      y\n");
}

#[test]
fn line_prefix_counts_toward_the_width() {
    let mut p = printer(12);
    p.line_prefix(M, "> ").unwrap();
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "aaaa,").unwrap();
    p.breakable(M, " ").unwrap();
    p.text(M, "bbbb").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "> [aaaa,\n bbbb]");
}

#[test]
fn line_prefix_off_a_line_start_is_plain_text() {
    let mut p = printer(79);
    p.text(M, "a").unwrap();
    p.line_prefix(M, "> ").unwrap();
    p.text(M, "b").unwrap();
    p.begin_group(M, 1, "[").unwrap();
    p.text(M, "1").unwrap();
    p.breakable(M, " ").unwrap();
    p.line_prefix(M, "> ").unwrap();
    p.text(M, "2").unwrap();
    p.end_group(M, "]").unwrap();
    assert_eq!(p.value().unwrap(), "a> b[1 > 2]");
}

#[test]
fn at_line_start_tracks_hard_breaks_shifts_speculation_and_splices() {
    let mut p = printer(79);
    assert!(p.at_line_start(M));
    p.text(M, "a").unwrap();
    assert!(!p.at_line_start(M));
    p.hard_break(M).unwrap();
    assert!(p.at_line_start(M));
    p.shift_indent(M, 2).unwrap();
    assert!(p.at_line_start(M));
    p.begin_speculative(M).unwrap();
    assert!(p.at_line_start(M));
    p.text(M, "b").unwrap();
    assert!(!p.at_line_start(M));
    p.abort_speculative(M).unwrap();
    assert!(p.at_line_start(M));
    p.breakable(M, " ").unwrap();
    assert!(!p.at_line_start(M));
    p.hard_break(M).unwrap();

    let slot = Target::Slot(p.deferred(M).unwrap());
    assert!(p.at_line_start(slot));
    assert!(p.at_line_start(M));
    p.text(slot, "c").unwrap();
    assert!(!p.at_line_start(slot));
    assert!(!p.at_line_start(M));
    p.hard_break(slot).unwrap();
    p.shift_indent(slot, 1).unwrap();
    assert!(p.at_line_start(slot));
    assert!(p.at_line_start(M));

    p.text(M, "d").unwrap();
    let mid_line = Target::Slot(p.deferred(M).unwrap());
    assert!(!p.at_line_start(mid_line));
    assert!(!p.at_line_start(M));
    p.resolve().unwrap();
    assert_eq!(p.value().unwrap(), "a\n \n  c\n  d");
}

#[test]
fn note_line_prefix_applies_to_every_line_and_survives_holding() {
    let mut p = printer(79);
    p.note(M, "a\nb", Some("> ")).unwrap();
    p.begin_speculative(M).unwrap();
    p.text(M, "let x = ").unwrap();
    p.note(M, "held", Some("> ")).unwrap();
    p.text(M, "1;").unwrap();
    p.hard_break(M).unwrap();
    p.commit_speculative(M).unwrap();
    assert_eq!(p.value().unwrap(), "> a\n> b\nlet x = 1;\n> held\n");
}

#[test]
fn blank_lines_and_trailing_breaks_keep_their_padding() {
    let mut p = printer(79);
    p.shift_indent(M, 2).unwrap();
    p.text(M, "a").unwrap();
    p.hard_break(M).unwrap();
    p.hard_break(M).unwrap();
    p.text(M, "b").unwrap();
    p.hard_break(M).unwrap();
    assert_eq!(p.value().unwrap(), "a\n  \n  b\n  ");
}
