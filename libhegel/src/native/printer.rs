//! A pretty-printer with deferred and speculative regions and line comments.
//!
//! The line-breaking core is a port of `hypothesis.vendor.pretty` (itself a
//! fork of `IPython.lib.pretty`, based on Ruby's `prettyprint.rb`
//! implementation of Oppen's prettyprinting algorithm in simplified form).
//! Output is built from three primitives: [`Printer::text`] emits unbreakable
//! text, [`Printer::breakable`] marks a point that renders as a separator if
//! the enclosing group fits on the line and as a newline plus indentation if
//! it does not, and [`Printer::begin_group`]/[`Printer::end_group`] delimit
//! the groups those decisions are made over. Breaking is all-or-nothing per
//! group and decided eagerly, outermost groups first, the moment buffered
//! output would exceed the maximum width.
//!
//! Two deliberate deviations from the Python original: `GroupQueue.deq`
//! iterated each depth level in reverse but deleted by forward index (only
//! self-consistent for single-entry levels) — here groups at a level are
//! considered oldest first; and `flush` accumulated the returned column with
//! `+=` where every other caller assigned it — here the column is always
//! assigned. The object-identity machinery (`known_object_printers`,
//! singleton printers, cycle detection by `id()`) is intentionally not
//! ported: representations are produced at generation time by the client, so
//! there is nothing to look up after the fact.
//!
//! Commands are buffered as they arrive and the document is laid out from
//! scratch on every [`Printer::value`] call. Rendering a complete command
//! list rather than streaming makes [`Printer::comment`] possible: a comment
//! attaches to the line being written and is emitted verbatim immediately
//! before that line's newline (or at the end of the document), it contributes
//! nothing to width accounting, and every group open at the comment's
//! position is forced to break — including break points seen before the
//! comment — because anything after a comment on its line would become part
//! of the comment. A comment-forced group also breaks before its closing
//! text (with leading whitespace trimmed from the close), so trailing
//! delimiters are not annotated by a comment on the group's last element.
//! The printer stores comment text verbatim: clients supply the full
//! rendered form, including the comment syntax of the language they are
//! printing for and any separating whitespace.
//!
//! On top of the core sits a recording layer, ported from the deferred
//! printing work in Hypothesis (`RepresentationPrinter.deferred`/`resolve`).
//! [`Printer::deferred`] opens a hole in the output and returns a [`SlotId`];
//! content written to the slot later — while the test body runs — is spliced
//! in at the hole's position, and because the document is laid out over the
//! complete content, line-breaking behaves exactly as if everything had been
//! printed inline. [`Printer::resolve`] closes the outstanding session:
//! every slot of the session dies and layout errors in its content surface.
//! [`Printer::begin_speculative`] buffers output that may be retracted:
//! commands are held until [`Printer::commit_speculative`] appends them to
//! their target or [`Printer::abort_speculative`] discards them, which is
//! how draw-time printing survives rejection (filters, collection rejection,
//! failed assumptions).
//!
//! Two line decorations sit outside the layout stream. [`Printer::block`]
//! opens a deferred slot whose every line is indented further than its
//! parent's: a block's indentation is applied to a line when the line gets
//! its first content, not folded into the break-point indentation, so it
//! ends exactly with the block — the parent's next line, written after the
//! block's last hard break, is back at the parent's indentation.
//! [`Printer::line_prefix`] puts text ahead of a line's indentation (a
//! worker attribution, say) when the target is at a hard line start;
//! [`Printer::at_line_start`] is how a client decides to record one.
//!
//! Text passed to [`Printer::text`] and [`Printer::comment`] must not
//! contain newlines; use [`Printer::hard_break`] instead so column and
//! indentation accounting stay correct. Widths are counted in `char`s.

use alloc::collections::VecDeque;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// An error from a [`Printer`] operation. Every error reports API misuse;
/// well-formed printing never fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrinterError {
    /// A write target was used after its content could no longer appear in
    /// the document: a [`SlotId`] after the session that created it was
    /// resolved or after the speculative region containing it was aborted,
    /// or any target once the document was read and sealed by
    /// [`Printer::resolve`] / [`Printer::value`].
    DeadSlot,
    /// `end_group` was executed with no group open.
    UnbalancedGroup,
    /// `commit_speculative`, `abort_speculative` or `speculative_value` was
    /// called with no open speculative region on the target.
    NoSpeculation,
    /// `value` was called while a deferred session was outstanding.
    UnresolvedDeferred,
    /// `resolve` was called with no deferred session outstanding.
    NothingToResolve,
    /// `set_max_width` asked for a different width after
    /// [`Printer::take_final`] had laid out part of the document.
    WidthFixed,
}

impl core::fmt::Display for PrinterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PrinterError::DeadSlot => "print region used after its printing session ended",
            PrinterError::UnbalancedGroup => "end_group without a matching begin_group",
            PrinterError::NoSpeculation => {
                "commit, abort or read without an open speculative region"
            }
            PrinterError::UnresolvedDeferred => "printer has unresolved deferred slots",
            PrinterError::NothingToResolve => "resolve called with no outstanding deferred slots",
            PrinterError::WidthFixed => {
                "max_width cannot change once part of the document is taken"
            }
        })
    }
}

impl core::error::Error for PrinterError {}

/// A handle to a deferred hole opened by [`Printer::deferred`]. Content
/// written to the slot is spliced in at the hole's position; after
/// [`Printer::resolve`] the slot is dead and all further writes error.
///
/// The generation tells a reclaimed slot (see [`Printer::release`]) from a
/// later slot at the same index. An id whose generation does not match names
/// nothing, and its splice renders nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlotId {
    index: usize,
    generation: u64,
}

/// Where a [`Printer`] operation writes: the main output, or a deferred slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The printer's main output.
    Main,
    /// The deferred slot with this id.
    Slot(SlotId),
}

#[derive(Debug, Clone)]
enum Cmd {
    Text(String),
    Breakable(String),
    IfBreak(String),
    HardBreak,
    BeginGroup { indent: usize, open: String },
    EndGroup { close: String },
    ShiftIndent(isize),
    Comment(String),
    Splice(SlotId),
    LinePrefix(String),
}

#[derive(Debug)]
enum Token {
    Text {
        content: String,
        width: usize,
    },
    Breakable {
        sep: String,
        width: usize,
        indent: isize,
        group: usize,
    },
    IfBreak {
        content: String,
        group: usize,
    },
    Comment {
        content: String,
    },
}

impl Token {
    fn width(&self) -> usize {
        match self {
            Token::Text { width, .. } | Token::Breakable { width, .. } => *width,
            Token::IfBreak { .. } | Token::Comment { .. } => 0,
        }
    }
}

#[derive(Debug)]
struct Group {
    depth: usize,
    indent: usize,
    pending: usize,
    want_break: bool,
    comment: bool,
}

#[derive(Debug)]
struct Slot {
    /// Where the slot's splice was recorded.
    parent: Target,
    /// How many handles write through this slot (see [`Printer::retain`]).
    holders: usize,
    commands: Vec<Cmd>,
    speculation: Vec<Vec<Cmd>>,
    pending_notes: Vec<Vec<Cmd>>,
    dead: bool,
    /// Columns every line of this slot is indented beyond its parent's
    /// lines (see [`Printer::block`]); 0 for a plain deferred slot.
    block_indent: usize,
    /// Whether the slot was opened at a hard line start of its parent, which
    /// is where its own first content stands until it has any.
    starts_line: bool,
}

#[derive(Debug)]
struct SlotEntry {
    generation: u64,
    slot: Option<Slot>,
}

/// The slots of a document. A reclaimed slot's index is reused with the next
/// generation.
#[derive(Debug, Default)]
struct Slots {
    entries: Vec<SlotEntry>,
    free: Vec<usize>,
}

impl Slots {
    fn get(&self, id: SlotId) -> Option<&Slot> {
        self.entries
            .get(id.index)
            .filter(|entry| entry.generation == id.generation)?
            .slot
            .as_ref()
    }

    fn get_mut(&mut self, id: SlotId) -> Option<&mut Slot> {
        self.entries
            .get_mut(id.index)
            .filter(|entry| entry.generation == id.generation)?
            .slot
            .as_mut()
    }

    fn insert(&mut self, slot: Slot) -> SlotId {
        let index = match self.free.pop() {
            Some(index) => {
                self.entries[index].slot = Some(slot);
                index
            }
            None => {
                self.entries.push(SlotEntry {
                    generation: 0,
                    slot: Some(slot),
                });
                self.entries.len() - 1
            }
        };
        SlotId {
            index,
            generation: self.entries[index].generation,
        }
    }

    fn remove(&mut self, id: SlotId) {
        let entry = &mut self.entries[id.index];
        entry.slot = None;
        entry.generation += 1;
        self.free.push(id.index);
    }

    fn iter_mut(&mut self) -> impl Iterator<Item = &mut Slot> {
        self.entries
            .iter_mut()
            .filter_map(|entry| entry.slot.as_mut())
    }

    fn is_stale(&self, cmd: &Cmd) -> bool {
        matches!(cmd, Cmd::Splice(id) if self.get(*id).is_none())
    }

    /// The last command of `cmds` that decides whether what follows starts
    /// a line. Indentation shifts and splices of reclaimed slots do not count.
    fn last_significant<'c>(&self, mut cmds: impl Iterator<Item = &'c Cmd>) -> Option<&'c Cmd> {
        cmds.find(|cmd| !matches!(cmd, Cmd::ShiftIndent(_)) && !self.is_stale(cmd))
    }
}

/// The layout of `cmds` when they are all text, which is the texts in
/// order: text never breaks, and a document of its own starts unindented.
/// Most drawn values print as text alone, and this skips building a
/// renderer for them.
fn plain_text(cmds: &[Cmd]) -> Option<String> {
    let mut len = 0;
    for cmd in cmds {
        match cmd {
            Cmd::Text(s) => len += s.len(),
            _ => return None,
        }
    }
    let mut out = String::with_capacity(len);
    for cmd in cmds {
        if let Cmd::Text(s) = cmd {
            out.push_str(s);
        }
    }
    Some(out)
}

fn note_cmds(text: &str, line_prefix: Option<&str>) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    for segment in text.split('\n') {
        if let Some(prefix) = line_prefix {
            cmds.push(Cmd::LinePrefix(prefix.to_string()));
        }
        if !segment.is_empty() {
            cmds.push(Cmd::Text(segment.to_string()));
        }
        cmds.push(Cmd::HardBreak);
    }
    cmds
}

fn splice_ids(cmds: &[Cmd]) -> Vec<SlotId> {
    cmds.iter()
        .filter_map(|cmd| match cmd {
            Cmd::Splice(id) => Some(*id),
            _ => None,
        })
        .collect()
}

/// The slot `id` names, unless it is dead or reclaimed.
fn live_slot(slots: &mut Slots, id: SlotId) -> Result<&mut Slot, PrinterError> {
    match slots.get_mut(id) {
        Some(slot) if !slot.dead => Ok(slot),
        _ => Err(PrinterError::DeadSlot),
    }
}

fn mark_comment_groups(slots: &Slots, cmds: &[Cmd], force: &mut Vec<bool>, stack: &mut Vec<usize>) {
    for cmd in cmds {
        match cmd {
            Cmd::BeginGroup { .. } => {
                force.push(false);
                stack.push(force.len() - 1);
            }
            Cmd::EndGroup { .. } => {
                stack.pop();
            }
            Cmd::Comment(_) => {
                for &id in stack.iter() {
                    force[id] = true;
                }
            }
            Cmd::Splice(id) => {
                if let Some(slot) = slots.get(*id) {
                    mark_comment_groups(slots, &slot.commands, force, stack);
                }
            }
            _ => {}
        }
    }
}

/// What layout after a line start outside every group depends on from the
/// lines before it: the break-point indentation in force, the padding the
/// line started with, and the state of the outermost group, which spans the
/// whole document — whether it broke, and whether it can still break.
#[derive(Debug, Clone, Copy, Default)]
struct Carry {
    indentation: isize,
    pad: isize,
    root_broken: bool,
    root_dequeued: bool,
}

/// How far [`Printer::take_final`] has looked into the main output, so that
/// each of its commands is examined once however often the document is
/// read. A slot spliced into it is examined whole once no handle writes
/// through it any more. We accept that a final slot holding a slot still
/// written through is examined again on every read until that one is final
/// too: that is quadratic only in a large slot around a long-held one,
/// which no frontend builds.
#[derive(Debug, Default)]
struct Scan {
    /// Position in the main output.
    pos: usize,
    /// Groups open at the position.
    depth: isize,
    /// Whether the position is past content on its line.
    mid_line: bool,
    /// The longest prefix of the main output that ends at a line start
    /// outside every group.
    cut: usize,
}

impl Scan {
    /// Follow `cmds` and the final slots they splice, and return whether
    /// all of them could be followed: not past a slot that is not final, or
    /// an `end_group` that closes no group, which makes the rest of the
    /// document fail to lay out.
    fn follow(&mut self, slots: &Slots, cmds: &[Cmd]) -> bool {
        for cmd in cmds {
            match cmd {
                Cmd::Splice(id) => match slots.get(*id) {
                    Some(slot) if slot.holders == 0 && slot.speculation.is_empty() => {
                        if !self.follow(slots, &slot.commands) {
                            return false;
                        }
                    }
                    Some(_) => return false,
                    None => {}
                },
                Cmd::EndGroup { .. } if self.depth == 0 => return false,
                Cmd::BeginGroup { .. } => {
                    self.depth += 1;
                    self.mid_line = true;
                }
                Cmd::EndGroup { .. } => {
                    self.depth -= 1;
                    self.mid_line = true;
                }
                Cmd::HardBreak => self.mid_line = false,
                Cmd::ShiftIndent(_) => {}
                _ => self.mid_line = true,
            }
        }
        true
    }
}

/// The fewest stale splices a sweep waits for, so that a small document is
/// not swept on every reclaimed slot.
const MIN_SWEEP_THRESHOLD: usize = 64;

/// The pretty printer. See the module docs for the printing model.
#[derive(Debug)]
pub struct Printer {
    max_width: usize,
    main: Vec<Cmd>,
    open_groups: isize,
    speculation: Vec<Vec<Cmd>>,
    pending_notes: Vec<Vec<Cmd>>,
    slots: Slots,
    /// Whether a slot was ever opened. Groups can span holes from then on,
    /// so group balance is not checked eagerly.
    had_slots: bool,
    /// An upper bound on the splices of reclaimed slots still in the
    /// document. An aborted speculative region can discard some of them.
    stale_splices: usize,
    sweep_threshold: usize,
    /// The layout state where the lines already taken by
    /// [`Printer::take_final`] end.
    carry: Carry,
    scan: Scan,
    /// Whether [`Printer::take_final`] has laid out any text, which fixes
    /// the width.
    taken: bool,
    pending_resolve: bool,
    sealed: bool,
    /// The laid-out document, rendered once on the first [`Printer::resolve`]
    /// / [`Printer::value`] after sealing and reused afterwards: sealing
    /// freezes the command list, so the layout cannot change.
    rendered: Option<String>,
}

impl Printer {
    /// Create a printer that tries to keep lines within `max_width` chars.
    pub fn new(max_width: usize) -> Printer {
        Printer {
            max_width,
            main: Vec::new(),
            open_groups: 0,
            speculation: Vec::new(),
            pending_notes: Vec::new(),
            slots: Slots::default(),
            had_slots: false,
            stale_splices: 0,
            sweep_threshold: MIN_SWEEP_THRESHOLD,
            carry: Carry::default(),
            scan: Scan::default(),
            taken: false,
            pending_resolve: false,
            sealed: false,
            rendered: None,
        }
    }

    /// The width this printer lays lines out to.
    pub fn max_width(&self) -> usize {
        self.max_width
    }

    /// Change the width lines are laid out to. Commands are recorded
    /// width-independently and the width is only consulted when the document
    /// is laid out, so this is safe until [`Printer::take_final`] lays out
    /// part of the document: from then on the width is fixed, and a
    /// different one is refused.
    pub fn set_max_width(&mut self, max_width: usize) -> Result<(), PrinterError> {
        if max_width != self.max_width {
            if self.taken {
                return Err(PrinterError::WidthFixed);
            }
            self.max_width = max_width;
            self.rendered = None;
        }
        Ok(())
    }

    /// Emit literal, unbreakable text. Must not contain newlines.
    ///
    /// Group-balance misuse (an `end_group` with no group open) is reported
    /// eagerly while the document has no deferred slots; once a slot exists,
    /// group structure may legitimately span holes, so imbalance surfaces at
    /// [`Printer::resolve`] or [`Printer::value`] instead.
    pub fn text(&mut self, target: Target, s: &str) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::Text(s.to_string()))
    }

    /// Emit a potential break point: renders as `sep` if the enclosing group
    /// fits on the line, and as a newline plus the current indentation if the
    /// group breaks.
    /// Emit `s` only if the innermost group open at this point renders
    /// broken; a group that fits on one line renders nothing here. `s` never
    /// counts toward width (measurement uses the flat form, which is empty).
    /// This is how a layout expresses text that only the multi-line form
    /// needs — e.g. Go's mandatory trailing comma before a composite
    /// literal's closing brace.
    pub fn if_break(&mut self, target: Target, s: &str) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::IfBreak(s.to_string()))
    }

    pub fn breakable(&mut self, target: Target, sep: &str) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::Breakable(sep.to_string()))
    }

    /// Emit an unconditional newline followed by the current indentation.
    pub fn hard_break(&mut self, target: Target) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::HardBreak)
    }

    /// Open a group: emit `open`, then increase the indentation by `indent`.
    /// Break decisions are made per group; see the module docs.
    pub fn begin_group(
        &mut self,
        target: Target,
        indent: usize,
        open: &str,
    ) -> Result<(), PrinterError> {
        self.dispatch(
            target,
            Cmd::BeginGroup {
                indent,
                open: open.to_string(),
            },
        )
    }

    /// Close the innermost group: undo the indentation its `begin_group`
    /// added, then emit `close`.
    pub fn end_group(&mut self, target: Target, close: &str) -> Result<(), PrinterError> {
        self.dispatch(
            target,
            Cmd::EndGroup {
                close: close.to_string(),
            },
        )
    }

    /// Adjust the indentation applied by subsequent break points by `delta`.
    pub fn shift_indent(&mut self, target: Target, delta: isize) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::ShiftIndent(delta))
    }

    /// Attach a comment to the line currently being written to `target`: the
    /// text is emitted verbatim at the end of that line, every group open at
    /// this position breaks, and the comment is excluded from width
    /// accounting. The text must be the full rendered form of the comment
    /// (e.g. `"  // like this"`) and must not contain newlines.
    pub fn comment(&mut self, target: Target, s: &str) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::Comment(s.to_string()))
    }

    /// Open a deferred hole at the current position of `target` and return
    /// its slot. Writes to the slot are spliced in at the hole's position.
    pub fn deferred(&mut self, target: Target) -> Result<SlotId, PrinterError> {
        self.open_slot(target, 0)
    }

    /// Open a block at the current position of `target`: a deferred slot
    /// whose every line is indented `indent` columns further than the lines
    /// of `target` (blocks nest, and their indentation adds up). The
    /// indentation is applied when a line gets its first content and is
    /// independent of the break-point indentation `begin_group` and
    /// `shift_indent` manage, so it also pads the continuation lines of a
    /// group broken inside the block. A block opened mid-line continues that
    /// line; its indentation shows from its first whole line on.
    pub fn block(&mut self, target: Target, indent: usize) -> Result<SlotId, PrinterError> {
        self.open_slot(target, indent)
    }

    fn open_slot(&mut self, target: Target, block_indent: usize) -> Result<SlotId, PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        if let Target::Slot(id) = target {
            live_slot(&mut self.slots, id)?;
        }
        let starts_line = self.at_line_start(target);
        let slot = self.slots.insert(Slot {
            parent: target,
            holders: 1,
            commands: Vec::new(),
            speculation: Vec::new(),
            pending_notes: Vec::new(),
            dead: false,
            block_indent,
            starts_line,
        });
        self.had_slots = true;
        self.dispatch(target, Cmd::Splice(slot))?;
        Ok(slot)
    }

    /// Whether the next content recorded on `target` starts a line: nothing
    /// has been recorded there yet (for a slot, it was opened at a line
    /// start), or the last thing recorded — in the innermost open
    /// speculative region, or committed — was a hard break, or a splice
    /// whose slot ends at one. Indentation shifts are looked past.
    /// Break points are not line starts: whether one breaks is decided at
    /// layout time.
    pub fn at_line_start(&self, target: Target) -> bool {
        let (commands, speculation, starts_line): (&[Cmd], &[Vec<Cmd>], bool) = match target {
            Target::Main => (&self.main, &self.speculation, true),
            Target::Slot(id) => self.slots.get(id).map_or((&[], &[], true), |slot| {
                (&slot.commands, &slot.speculation, slot.starts_line)
            }),
        };
        let last = self.slots.last_significant(
            speculation
                .iter()
                .rev()
                .flat_map(|buf| buf.iter().rev())
                .chain(commands.iter().rev()),
        );
        match last {
            Some(cmd) => self.ends_line(cmd),
            None => starts_line,
        }
    }

    fn ends_line(&self, cmd: &Cmd) -> bool {
        match cmd {
            Cmd::HardBreak => true,
            Cmd::Splice(id) => self.slots.get(*id).is_some_and(|slot| {
                match self.slots.last_significant(slot.commands.iter().rev()) {
                    Some(cmd) => self.ends_line(cmd),
                    None => slot.starts_line,
                }
            }),
            _ => false,
        }
    }

    /// Put `s` ahead of the line about to start on `target`: it renders
    /// before the line's indentation (block and break-point indentation
    /// alike) and counts toward the line's width. Meant for a target that
    /// [`Printer::at_line_start`] reports true for; anywhere else it is
    /// plain text. Must not contain newlines.
    pub fn line_prefix(&mut self, target: Target, s: &str) -> Result<(), PrinterError> {
        self.dispatch(target, Cmd::LinePrefix(s.to_string()))
    }

    /// Open a speculative region on `target`: subsequent writes to it buffer
    /// until [`Printer::commit_speculative`] emits them or
    /// [`Printer::abort_speculative`] discards them.
    pub fn begin_speculative(&mut self, target: Target) -> Result<(), PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        match target {
            Target::Main => self.speculation.push(Vec::new()),
            Target::Slot(id) => {
                let slot = live_slot(&mut self.slots, id)?;
                slot.speculation.push(Vec::new());
            }
        }
        Ok(())
    }

    /// Close the innermost speculative region on `target`, keeping its
    /// content. Committing into the main output validates group balance and
    /// rejects atomically, leaving the region open. Closing the outermost
    /// region releases the notes held while it was open (see
    /// [`Printer::note`]).
    pub fn commit_speculative(&mut self, target: Target) -> Result<(), PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        match target {
            Target::Main => {
                if self.speculation.is_empty() {
                    return Err(PrinterError::NoSpeculation);
                }
                if self.speculation.len() > 1 {
                    let buf = self.speculation.pop().unwrap();
                    self.speculation.last_mut().unwrap().extend(buf);
                    return Ok(());
                }
                let sound = !self.had_slots;
                let mut balance = self.open_groups;
                for cmd in self.speculation.last().unwrap() {
                    match cmd {
                        Cmd::BeginGroup { .. } => balance += 1,
                        Cmd::EndGroup { .. } => {
                            balance -= 1;
                            if sound && balance < 0 {
                                return Err(PrinterError::UnbalancedGroup);
                            }
                        }
                        _ => {}
                    }
                }
                let buf = self.speculation.pop().unwrap();
                if buf.iter().any(|cmd| matches!(cmd, Cmd::Splice(_))) {
                    self.pending_resolve = true;
                }
                self.open_groups = balance;
                self.main.extend(buf);
            }
            Target::Slot(id) => {
                let slot = live_slot(&mut self.slots, id)?;
                let buf = slot.speculation.pop().ok_or(PrinterError::NoSpeculation)?;
                if let Some(outer) = slot.speculation.last_mut() {
                    outer.extend(buf);
                    return Ok(());
                }
                slot.commands.extend(buf);
            }
        }
        self.release_held_notes(target);
        Ok(())
    }

    /// Close the innermost speculative region on `target`, discarding its
    /// content. Deferred slots opened inside the region die with it. Closing
    /// the outermost region releases the notes held while it was open (see
    /// [`Printer::note`]): a note is never part of the retracted content.
    pub fn abort_speculative(&mut self, target: Target) -> Result<(), PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        let (buf, outermost) = match target {
            Target::Main => {
                let buf = self.speculation.pop().ok_or(PrinterError::NoSpeculation)?;
                (buf, self.speculation.is_empty())
            }
            Target::Slot(id) => {
                let slot = live_slot(&mut self.slots, id)?;
                let buf = slot.speculation.pop().ok_or(PrinterError::NoSpeculation)?;
                (buf, slot.speculation.is_empty())
            }
        };
        self.kill_splices(&buf);
        if outermost {
            self.release_held_notes(target);
        }
        Ok(())
    }

    /// Lay out the content of the innermost speculative region open on
    /// `target` as a document of its own, leaving the region open. Deferred
    /// slots opened inside it contribute what they hold so far. This is how
    /// a client reads back the representation of one draw.
    pub fn speculative_value(&self, target: Target) -> Result<String, PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        let buf = match target {
            Target::Main => self.speculation.last(),
            Target::Slot(id) => match self.slots.get(id) {
                Some(slot) if !slot.dead => slot.speculation.last(),
                _ => return Err(PrinterError::DeadSlot),
            },
        }
        .ok_or(PrinterError::NoSpeculation)?;
        match plain_text(buf) {
            Some(text) => Ok(text),
            None => self.render_alone(buf),
        }
    }

    /// Lay out `cmds` as a document of their own at this printer's width.
    fn render_alone(&self, cmds: &[Cmd]) -> Result<String, PrinterError> {
        let mut force = vec![false];
        let mut stack = Vec::new();
        mark_comment_groups(&self.slots, cmds, &mut force, &mut stack);
        let mut renderer = Renderer::new(self.max_width, &self.slots, force, Carry::default());
        renderer.run(cmds)?;
        Ok(renderer.finish())
    }

    fn release_held_notes(&mut self, target: Target) {
        let held = match target {
            Target::Main => Some((&mut self.pending_notes, &mut self.main)),
            Target::Slot(id) => self
                .slots
                .get_mut(id)
                .map(|slot| (&mut slot.pending_notes, &mut slot.commands)),
        };
        if let Some((notes, commands)) = held {
            for note in core::mem::take(notes) {
                commands.extend(note);
            }
        }
    }

    /// Close the outstanding deferred session and seal the document (see
    /// [`Printer::seal`]): every slot dies, open speculative regions on any
    /// target are aborted, and layout errors in the spliced content surface
    /// here.
    pub fn resolve(&mut self) -> Result<(), PrinterError> {
        if !self.pending_resolve {
            return Err(PrinterError::NothingToResolve);
        }
        self.seal();
        self.pending_resolve = false;
        self.rendered_output()?;
        Ok(())
    }

    /// Lay out the document and return everything printed so far. Reading
    /// the document seals it exactly like [`Printer::resolve`] does.
    pub fn value(&mut self) -> Result<&str, PrinterError> {
        if self.pending_resolve {
            return Err(PrinterError::UnresolvedDeferred);
        }
        self.seal();
        self.rendered_output()
    }

    /// The rendered document, laying it out on the first call and reusing
    /// the result afterwards.
    fn rendered_output(&mut self) -> Result<&str, PrinterError> {
        if self.rendered.is_none() {
            self.rendered = Some(self.render()?);
        }
        Ok(self.rendered.as_deref().unwrap())
    }

    /// Seal the document: an open speculative region on any target — a
    /// straggler thread caught mid-draw when the document is read — is
    /// aborted, since uncommitted content was never part of the document;
    /// every slot dies; and all later writes on any target, the main output
    /// included, are dead-region errors. Sealing is what lets a reader
    /// render a document other writers may still hold handles to: their
    /// late writes become harmless no-ops instead of corrupting (or
    /// blocking) the rendered output.
    fn seal(&mut self) {
        self.speculation.clear();
        for slot in self.slots.iter_mut() {
            slot.speculation.clear();
            slot.dead = true;
        }
        self.sealed = true;
    }

    /// Whether `slot` can still be written to.
    pub fn slot_is_live(&self, slot: SlotId) -> bool {
        self.slots.get(slot).is_some_and(|slot| !slot.dead)
    }

    /// Record one more handle writing through `slot`. A slot starts with one
    /// handle, the one that opened it.
    pub fn retain(&mut self, slot: SlotId) {
        if let Some(slot) = self.slots.get_mut(slot) {
            slot.holders += 1;
        }
    }

    /// Record that a handle writing through `slot` is gone. When the last
    /// handle goes, abort the speculative regions still open on the slot,
    /// because nothing can close them. Then reclaim the slot if it holds no
    /// content, and each parent that this leaves empty with no handles. The
    /// splice of a reclaimed slot renders nothing. A slot with no handles
    /// left is final: [`Printer::take_final`] may take it, so it must not be
    /// retained or written to any more.
    pub fn release(&mut self, slot: SlotId) {
        if self.sealed {
            return;
        }
        let abandoned = self
            .slots
            .get_mut(slot)
            .map(|released| {
                released.holders = released.holders.saturating_sub(1);
                if released.holders == 0 {
                    core::mem::take(&mut released.speculation)
                } else {
                    Vec::new()
                }
            })
            .unwrap_or_default();
        if !abandoned.is_empty() {
            for buf in &abandoned {
                self.kill_splices(buf);
            }
            self.release_held_notes(Target::Slot(slot));
        }
        let mut id = slot;
        let mut reclaimed = false;
        while let Some(slot) = self.slots.get(id) {
            if slot.holders > 0 || !self.is_blank(slot) {
                break;
            }
            let parent = slot.parent;
            self.slots.remove(id);
            reclaimed = true;
            match parent {
                Target::Slot(parent) => id = parent,
                Target::Main => break,
            }
        }
        if reclaimed {
            self.stale_splices += 1;
            if self.stale_splices >= self.sweep_threshold {
                self.sweep();
            }
        }
    }

    fn is_blank(&self, slot: &Slot) -> bool {
        slot.speculation.is_empty()
            && slot.pending_notes.is_empty()
            && slot.commands.iter().all(|cmd| self.slots.is_stale(cmd))
    }

    /// Remove the splices of reclaimed slots from every command list. The
    /// next sweep waits for as many stale splices as there are commands left,
    /// so the cost of a sweep is proportional to the splices it removes.
    fn sweep(&mut self) {
        let live: Vec<Option<u64>> = self
            .slots
            .entries
            .iter()
            .map(|entry| entry.slot.as_ref().map(|_| entry.generation))
            .collect();
        let stale = |cmd: &Cmd| {
            matches!(cmd, Cmd::Splice(id)
                if live.get(id.index).copied().flatten() != Some(id.generation))
        };
        let mut remaining = 0;
        let slot_buffers = self.slots.iter_mut().flat_map(|slot| {
            core::iter::once(&mut slot.commands).chain(slot.speculation.iter_mut())
        });
        for buf in core::iter::once(&mut self.main)
            .chain(self.speculation.iter_mut())
            .chain(slot_buffers)
        {
            buf.retain(|cmd| !stale(cmd));
            remaining += buf.len();
        }
        self.stale_splices = 0;
        self.sweep_threshold = remaining.max(MIN_SWEEP_THRESHOLD);
        self.scan = Scan::default();
    }

    /// Whether the main output can still be written to: `false` once the
    /// document has been read and sealed.
    pub fn main_is_live(&self) -> bool {
        !self.sealed
    }

    /// Append a note to `target`: each `\n`-separated line of `text` is
    /// emitted as literal text followed by a hard break, so a note always
    /// occupies whole lines and keeps width accounting correct even when the
    /// note contains newlines. With a `line_prefix`, every line of the note
    /// gets it (see [`Printer::line_prefix`]).
    ///
    /// A note appended while a speculative region is open on `target` — a
    /// value is being printed, and the note comes from inside its generation
    /// — is held back rather than spliced into that value's line, and
    /// appended when the outermost region on the target closes, whether by
    /// [`Printer::commit_speculative`] or [`Printer::abort_speculative`].
    /// Held notes die with the target if the document is sealed first.
    /// Errors only for a dead target.
    pub fn note(
        &mut self,
        target: Target,
        text: &str,
        line_prefix: Option<&str>,
    ) -> Result<(), PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        let held = match target {
            Target::Main => (!self.speculation.is_empty()).then_some(&mut self.pending_notes),
            Target::Slot(id) => {
                let slot = live_slot(&mut self.slots, id)?;
                (!slot.speculation.is_empty()).then_some(&mut slot.pending_notes)
            }
        };
        let cmds = note_cmds(text, line_prefix);
        if let Some(held) = held {
            held.push(cmds);
            return Ok(());
        }
        for cmd in cmds {
            self.dispatch(target, cmd)?;
        }
        Ok(())
    }

    fn dispatch(&mut self, target: Target, cmd: Cmd) -> Result<(), PrinterError> {
        if self.sealed {
            return Err(PrinterError::DeadSlot);
        }
        match target {
            Target::Main => {
                if let Some(buf) = self.speculation.last_mut() {
                    buf.push(cmd);
                    return Ok(());
                }
                match &cmd {
                    Cmd::BeginGroup { .. } => self.open_groups += 1,
                    Cmd::EndGroup { .. } => {
                        if !self.had_slots && self.open_groups == 0 {
                            return Err(PrinterError::UnbalancedGroup);
                        }
                        self.open_groups -= 1;
                    }
                    Cmd::Splice(_) => self.pending_resolve = true,
                    _ => {}
                }
                self.main.push(cmd);
                Ok(())
            }
            Target::Slot(id) => {
                let slot = live_slot(&mut self.slots, id)?;
                if let Some(buf) = slot.speculation.last_mut() {
                    buf.push(cmd);
                } else {
                    slot.commands.push(cmd);
                }
                Ok(())
            }
        }
    }

    fn kill_splices(&mut self, cmds: &[Cmd]) {
        for id in self.subtree_ids(cmds) {
            if let Some(slot) = self.slots.get_mut(id) {
                slot.dead = true;
            }
        }
    }

    /// The slots spliced into `cmds`, directly or through other slots.
    fn subtree_ids(&self, cmds: &[Cmd]) -> Vec<SlotId> {
        let mut ids = Vec::new();
        let mut work = splice_ids(cmds);
        while let Some(id) = work.pop() {
            if let Some(slot) = self.slots.get(id) {
                ids.push(id);
                work.extend(splice_ids(&slot.commands));
                for buf in &slot.speculation {
                    work.extend(splice_ids(buf));
                }
            }
        }
        ids
    }

    fn render(&self) -> Result<String, PrinterError> {
        Ok(self.render_cmds(&self.main)?.finish())
    }

    fn render_cmds<'s>(&'s self, cmds: &'s [Cmd]) -> Result<Renderer<'s>, PrinterError> {
        let mut force = vec![false];
        let mut stack = Vec::new();
        mark_comment_groups(&self.slots, cmds, &mut force, &mut stack);
        let mut renderer = Renderer::new(self.max_width, &self.slots, force, self.carry);
        renderer.run(cmds)?;
        Ok(renderer)
    }

    /// Lay out and remove the part of the main output that nothing can
    /// change any more, returning its text. That is the longest prefix
    /// ending at a line start outside every group whose slots have no
    /// handle or speculative region left to write through them: later content
    /// cannot change how it breaks. Reading the document piecewise this
    /// way, and the rest with [`Printer::take_rest`], gives exactly what
    /// [`Printer::value`] would have, while the document only keeps what
    /// may still change. The prefix never holds an unmatched `end_group`,
    /// so its layout does not fail in practice; an error is the layout's.
    pub fn take_final(&mut self) -> Result<String, PrinterError> {
        if self.sealed {
            return Ok(String::new());
        }
        let cut = self.final_prefix_len();
        if cut == 0 {
            return Ok(String::new());
        }
        let (text, carry) = self.render_cmds(&self.main[..cut])?.finish_chunk();
        self.carry = carry;
        self.taken |= !text.is_empty();
        self.scan.pos -= cut;
        self.scan.cut = 0;
        let prefix: Vec<Cmd> = self.main.drain(..cut).collect();
        for id in self.subtree_ids(&prefix) {
            self.slots.remove(id);
        }
        Ok(text)
    }

    /// Seal the document and lay out what [`Printer::take_final`] has not
    /// taken.
    pub fn take_rest(&mut self) -> Result<String, PrinterError> {
        self.seal();
        let text = self.render()?;
        self.main.clear();
        Ok(text)
    }

    /// Advance the scan as far as the document is final, and return the
    /// length of the longest prefix of the main output it found that ends at
    /// a line start outside every group.
    fn final_prefix_len(&mut self) -> usize {
        let Printer {
            scan, slots, main, ..
        } = self;
        while let Some(cmd) = main.get(scan.pos) {
            let (depth, mid_line) = (scan.depth, scan.mid_line);
            if !scan.follow(slots, core::slice::from_ref(cmd)) {
                (scan.depth, scan.mid_line) = (depth, mid_line);
                break;
            }
            scan.pos += 1;
            if scan.depth == 0 && !scan.mid_line {
                scan.cut = scan.pos;
            }
        }
        scan.cut
    }
}

struct Renderer<'a> {
    max_width: usize,
    slots: &'a Slots,
    force_break: Vec<bool>,
    out: String,
    output_width: usize,
    at_line_start: bool,
    /// The break-point indentation of the line being written, held until
    /// the line's first content arrives: the padding actually written is
    /// this plus the block indentation current at that moment, behind any
    /// line prefix. `None` once the line has content (or its padding out).
    pending_pad: Option<isize>,
    /// Summed indentation of the blocks whose splices are being rendered.
    block_indent: usize,
    buffer: VecDeque<Token>,
    buffer_width: usize,
    pending_comments: String,
    indentation: isize,
    groups: Vec<Group>,
    group_stack: Vec<usize>,
    group_queue: Vec<Vec<usize>>,
}

impl<'a> Renderer<'a> {
    /// A renderer for a document whose earlier lines were already laid out
    /// (see [`Printer::take_final`]), leaving `carry` behind.
    fn new(
        max_width: usize,
        slots: &'a Slots,
        force_break: Vec<bool>,
        carry: Carry,
    ) -> Renderer<'a> {
        Renderer {
            max_width,
            slots,
            force_break,
            out: String::new(),
            output_width: carry.pad.max(0) as usize,
            at_line_start: true,
            pending_pad: Some(carry.pad),
            block_indent: 0,
            buffer: VecDeque::new(),
            buffer_width: 0,
            pending_comments: String::new(),
            indentation: carry.indentation,
            groups: vec![Group {
                depth: 0,
                indent: 0,
                pending: 0,
                want_break: carry.root_broken,
                comment: false,
            }],
            group_stack: vec![0],
            group_queue: vec![if carry.root_dequeued {
                Vec::new()
            } else {
                vec![0]
            }],
        }
    }

    fn run(&mut self, cmds: &'a [Cmd]) -> Result<(), PrinterError> {
        for cmd in cmds {
            self.execute(cmd)?;
        }
        Ok(())
    }

    fn execute(&mut self, cmd: &'a Cmd) -> Result<(), PrinterError> {
        match cmd {
            Cmd::Text(s) => self.text(s),
            Cmd::Breakable(sep) => self.breakable(sep),
            Cmd::IfBreak(s) => self.if_break(s),
            Cmd::HardBreak => self.newline(),
            Cmd::BeginGroup { indent, open } => self.begin_group(*indent, open),
            Cmd::EndGroup { close } => return self.end_group(close),
            Cmd::ShiftIndent(delta) => self.indentation += delta,
            Cmd::Comment(s) => self.comment(s),
            Cmd::Splice(id) => {
                let Some(slot) = self.slots.get(*id) else {
                    return Ok(());
                };
                self.set_block_indent(self.block_indent + slot.block_indent);
                self.run(&slot.commands)?;
                self.set_block_indent(self.block_indent - slot.block_indent);
            }
            Cmd::LinePrefix(s) => self.line_prefix(s),
        }
        Ok(())
    }

    /// Enter or leave blocks. A line with no content yet is as wide as the
    /// padding it will get, which includes the block indentation in force
    /// when its content arrives.
    fn set_block_indent(&mut self, block_indent: usize) {
        self.block_indent = block_indent;
        if let Some(indent) = self.pending_pad {
            self.output_width = block_indent + indent.max(0) as usize;
        }
    }

    /// The text laid out so far, ending at a line start, and the layout
    /// state there. The line's padding is left to the renderer of what
    /// follows.
    fn finish_chunk(mut self) -> (String, Carry) {
        self.flush();
        let carry = Carry {
            indentation: self.indentation,
            pad: self.pending_pad.unwrap_or_default(),
            root_broken: self.groups[0].want_break,
            root_dequeued: !self.group_queue[0].contains(&0),
        };
        (self.out, carry)
    }

    fn finish(mut self) -> String {
        self.flush();
        self.emit_pending_pad();
        let pending = core::mem::take(&mut self.pending_comments);
        self.out.push_str(&pending);
        self.out
    }

    /// Write the padding of a line that has none yet: its held break-point
    /// indentation plus the block indentation in force now.
    fn emit_pending_pad(&mut self) {
        if let Some(indent) = self.pending_pad.take() {
            let pad = self.block_indent + indent.max(0) as usize;
            self.out.push_str(&" ".repeat(pad));
            self.output_width = pad;
        }
    }

    /// Write `s`, `width` chars wide, to the current line, padding the line
    /// first if this is its first content.
    fn push_content(&mut self, s: &str, width: usize) {
        if width > 0 {
            self.emit_pending_pad();
            self.at_line_start = false;
        }
        self.out.push_str(s);
        self.output_width += width;
    }

    /// End the current line — writing its padding if it never got content,
    /// and its comments — and start the next at break-point indentation
    /// `indent`.
    fn start_line(&mut self, indent: isize) {
        self.emit_pending_pad();
        self.emit_pending_comments();
        self.out.push('\n');
        self.pending_pad = Some(indent);
        self.output_width = self.block_indent + indent.max(0) as usize;
        self.at_line_start = true;
    }

    fn line_prefix(&mut self, s: &str) {
        if self.buffer.is_empty() && self.pending_pad.is_some() {
            let width = s.chars().count();
            self.out.push_str(s);
            self.emit_pending_pad();
            self.output_width += width;
            if width > 0 {
                self.at_line_start = false;
            }
        } else {
            self.text(s);
        }
    }

    fn text(&mut self, s: &str) {
        let width = s.chars().count();
        if self.buffer.is_empty() {
            self.push_content(s, width);
        } else {
            match self.buffer.back_mut() {
                Some(Token::Text { content, width: w }) => {
                    content.push_str(s);
                    *w += width;
                }
                _ => self.buffer.push_back(Token::Text {
                    content: s.to_string(),
                    width,
                }),
            }
            self.buffer_width += width;
            self.break_outer_groups();
        }
    }

    fn breakable(&mut self, sep: &str) {
        let group = *self.group_stack.last().unwrap();
        if self.groups[group].want_break {
            self.newline();
        } else {
            let width = sep.chars().count();
            self.buffer.push_back(Token::Breakable {
                sep: sep.to_string(),
                width,
                indent: self.indentation,
                group,
            });
            self.groups[group].pending += 1;
            self.buffer_width += width;
            self.break_outer_groups();
        }
    }

    fn if_break(&mut self, s: &str) {
        let group = *self.group_stack.last().unwrap();
        if self.groups[group].want_break {
            self.text(s);
        } else {
            self.buffer.push_back(Token::IfBreak {
                content: s.to_string(),
                group,
            });
        }
    }

    fn comment(&mut self, s: &str) {
        if self.buffer.is_empty() {
            self.pending_comments.push_str(s);
        } else {
            self.buffer.push_back(Token::Comment {
                content: s.to_string(),
            });
        }
    }

    fn emit_pending_comments(&mut self) {
        let pending = core::mem::take(&mut self.pending_comments);
        self.out.push_str(&pending);
    }

    fn newline(&mut self) {
        self.flush();
        self.start_line(self.indentation);
    }

    fn begin_group(&mut self, indent: usize, open: &str) {
        if !open.is_empty() {
            self.text(open);
        }
        let depth = self.groups[*self.group_stack.last().unwrap()].depth + 1;
        let id = self.groups.len();
        let comment = self.force_break[id];
        self.groups.push(Group {
            depth,
            indent,
            pending: 0,
            want_break: comment,
            comment,
        });
        self.group_stack.push(id);
        if self.group_queue.len() <= depth {
            self.group_queue.resize_with(depth + 1, Vec::new);
        }
        self.group_queue[depth].push(id);
        self.indentation += indent as isize;
    }

    fn end_group(&mut self, close: &str) -> Result<(), PrinterError> {
        if self.group_stack.len() == 1 {
            return Err(PrinterError::UnbalancedGroup);
        }
        let id = self.group_stack.pop().unwrap();
        self.indentation -= self.groups[id].indent as isize;
        let close = if self.groups[id].comment {
            // A breakable the client placed before the close has already
            // started the fresh line; add the close's own break only when
            // the close would otherwise share a line with content.
            if !(self.buffer.is_empty() && self.at_line_start) {
                self.newline();
            }
            close.trim_start()
        } else {
            close
        };
        if self.groups[id].pending == 0 {
            self.queue_remove(id);
        }
        if !close.is_empty() {
            self.text(close);
        }
        Ok(())
    }

    fn queue_remove(&mut self, id: usize) {
        let level = &mut self.group_queue[self.groups[id].depth];
        if let Some(pos) = level.iter().position(|&group| group == id) {
            level.remove(pos);
        }
    }

    fn break_outer_groups(&mut self) {
        while self.output_width + self.buffer_width > self.max_width {
            let Some(id) = self.deq() else {
                return;
            };
            while self.groups[id].pending > 0 {
                let token = self.buffer.pop_front().unwrap();
                self.buffer_width -= token.width();
                self.output_token(token);
            }
            while matches!(
                self.buffer.front(),
                Some(Token::Text { .. } | Token::IfBreak { .. } | Token::Comment { .. })
            ) {
                let token = self.buffer.pop_front().unwrap();
                self.buffer_width -= token.width();
                self.output_token(token);
            }
        }
    }

    fn deq(&mut self) -> Option<usize> {
        for level in self.group_queue.iter_mut() {
            if let Some(pos) = level
                .iter()
                .position(|&group| self.groups[group].pending > 0)
            {
                let id = level.remove(pos);
                self.groups[id].want_break = true;
                return Some(id);
            }
            for &group in level.iter() {
                self.groups[group].want_break = true;
            }
            level.clear();
        }
        None
    }

    fn output_token(&mut self, token: Token) {
        match token {
            Token::Text { content, width } => self.push_content(&content, width),
            Token::IfBreak { content, group } => {
                if self.groups[group].want_break {
                    let width = content.chars().count();
                    self.push_content(&content, width);
                }
            }
            Token::Comment { content } => {
                self.pending_comments.push_str(&content);
            }
            Token::Breakable {
                sep,
                width,
                indent,
                group,
            } => {
                self.groups[group].pending -= 1;
                if self.groups[group].want_break {
                    self.start_line(indent);
                } else {
                    if self.groups[group].pending == 0 {
                        self.queue_remove(group);
                    }
                    self.push_content(&sep, width);
                }
            }
        }
    }

    fn flush(&mut self) {
        while let Some(token) = self.buffer.pop_front() {
            self.output_token(token);
        }
        self.buffer_width = 0;
    }
}

#[cfg(test)]
#[path = "../../tests/embedded/native/printer_tests.rs"]
mod tests;
