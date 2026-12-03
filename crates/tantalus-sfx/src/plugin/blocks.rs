//! Ahead-of-run translation of the decoded effect scripts into basic blocks
//! (override bit [`super::overrides::bit::ScriptBlocks`], used by the
//! `PsxInterpreterRun` override; the translated interpreter stays the
//! reference).
//!
//! `MipsDecodeAll` turns each script into one 16-byte record per word and
//! `PsxInterpreterRun` steps through them one at a time: per record it bumps
//! the thread's pc and record pointer in memory, runs the record, takes a
//! pending branch, re-reads the current bank and tests the pc. A block here
//! is a run of records from one entry, cut where control can leave:
//!
//! - straight-line records (everything but the jumps, branches and `break`)
//!   run back to back, and the pc and record pointer are stored once, at the
//!   end (the per-record stores are dead: only a jump, `break` or a native
//!   call reads them, and none can run inside a block);
//! - a branch and its delay slot are folded: the condition and the link are
//!   evaluated at the branch, the delay record runs, then the branch is taken
//!   directly. The pending-branch flag stays 0 (the interpreter sets it and
//!   clears it again before anything can read it); its target word is still
//!   written, as the interpreter leaves it;
//! - `break`, a branch whose delay slot is itself a branch or `break`, and a
//!   record that cannot be read end the block before them; the interpreter
//!   runs those one record at a time.
//!
//! Blocks are cached by the address of their first record. Decoded record
//! buffers are never freed or rewritten (`Memory::alloc` never reuses an
//! address; a new decode gets a new buffer), so an address keeps its block.

use super::rt::*;

/// One record to run: its opcode index, operands and address.
#[derive(Debug, Clone, Copy)]
pub struct Record {
    pub op: u16,
    pub a: i32,
    pub b: i32,
    pub c: i32,
    pub at: u64,
}

/// How a block's branch decides.
#[derive(Debug, Clone, Copy)]
pub enum Condition {
    /// `j`, `jal`, `b`: to the record's target.
    Always,
    /// `jr`, `jalr`: to the register's value.
    Register,
    Equal,
    NotEqual,
    AtLeastZero,
    BelowZero,
    AtMostZero,
    AboveZero,
}

/// A block's closing branch and its delay slot.
#[derive(Debug, Clone, Copy)]
pub struct Branch {
    pub record: Record,
    pub condition: Condition,
    /// The register that gets the return address when the branch links
    /// (31, or `rd` of `jalr`), and whether it links only when taken.
    pub link: Option<i32>,
    pub link_when_taken: bool,
    pub delay: Record,
}

#[derive(Debug, Clone)]
pub struct Block {
    pub records: Vec<Record>,
    pub branch: Option<Branch>,
}

impl Block {
    /// Records the block stands for (the branch and its delay slot included).
    pub fn len(&self) -> usize {
        self.records.len() + if self.branch.is_some() { 2 } else { 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The most records a block takes.
const MAX_RECORDS: usize = 256;

fn is_branch(op: u16) -> bool {
    matches!(op, 5 | 6 | 0x32..=0x3C)
}

/// Opcodes that run inside a block: all but the jumps, branches and `break`
/// (0x42 restarts the thread).
fn is_straight(op: u16) -> bool {
    !is_branch(op) && op != 0x42
}

fn branch(record: Record, delay: Record) -> Branch {
    let (condition, link, link_when_taken) = match record.op {
        5 => (
            Condition::Register,
            (record.a != 0).then_some(record.a),
            false,
        ),
        6 => (Condition::Register, None, false),
        0x32 | 0x3C => (Condition::Always, None, false),
        0x33 => (Condition::Always, Some(31), false),
        0x34 => (Condition::Equal, None, false),
        0x35 => (Condition::NotEqual, None, false),
        0x36 => (Condition::AtLeastZero, None, false),
        0x37 => (Condition::BelowZero, None, false),
        0x38 => (Condition::BelowZero, Some(31), true),
        0x39 => (Condition::AtLeastZero, Some(31), true),
        0x3A => (Condition::AtMostZero, None, false),
        _ => (Condition::AboveZero, None, false),
    };
    Branch {
        record,
        condition,
        link,
        link_when_taken,
        delay,
    }
}

impl Plugin {
    fn read_record(&self, at: u64) -> Option<(Record, u16)> {
        let bytes = self.m.bytes(at, 16).ok()?;
        let word = |i: usize| i32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
        Some((
            Record {
                op: u16::from_le_bytes([bytes[0], bytes[1]]),
                a: word(4),
                b: word(8),
                c: word(12),
                at,
            },
            u16::from_le_bytes([bytes[2], bytes[3]]),
        ))
    }

    /// The block that starts at record `at` (cached).
    pub fn script_block(&mut self, at: u64) -> std::sync::Arc<Block> {
        if let Some(block) = self.blocks.get(&at) {
            return block.clone();
        }
        let mut records = Vec::new();
        let mut branch_end = None;
        let mut next = at;
        while records.len() < MAX_RECORDS {
            let Some((record, delayed)) = self.read_record(next) else {
                break;
            };
            if is_straight(record.op) && delayed == 0 {
                records.push(record);
                next = next.wrapping_add(16);
                continue;
            }
            if is_branch(record.op)
                && delayed != 0
                && let Some((delay, flag)) = self.read_record(next.wrapping_add(16))
                && is_straight(delay.op)
                && flag == 0
            {
                branch_end = Some(branch(record, delay));
            }
            break;
        }
        let block = std::sync::Arc::new(Block {
            records,
            branch: branch_end,
        });
        self.blocks.insert(at, block.clone());
        block
    }

    /// One straight-line record: the fast step, or the translated one for
    /// the rest (multiply and divide, GTE, coprocessor no-ops).
    #[inline(always)]
    fn run_record(&mut self, a1: i64, gpr: u64, record: &Record) {
        if !self.interpreter_step(a1, gpr, record.at, record.op, record.a, record.b, record.c) {
            self.PsxInterpreterRunStep(a1, gpr, record.at);
        }
    }

    /// Runs `block`, which starts at the current record of bank `bank`
    /// (thread at `thread`), as that many interpreter steps would.
    pub fn run_script_block(&mut self, a1: i64, gpr: u64, bank: i64, thread: u64, block: &Block) {
        let ctx = a1 as u64;
        let pc0 = self.ld::<i32>(thread.wrapping_add(8));
        let first = self.ld::<u64>(thread.wrapping_add(0x10));
        for record in &block.records {
            self.run_record(a1, gpr, record);
        }
        let Some(branch) = &block.branch else {
            let n = block.records.len();
            self.st::<i32>(thread.wrapping_add(8), pc0.wrapping_add(4 * n as i32));
            self.st::<u64>(thread.wrapping_add(0x10), first.wrapping_add(16 * n as u64));
            return;
        };
        let record = &branch.record;
        #[cfg(feature = "instrument")]
        super::instrument::opcode(record.op);
        let reg = |s: &Self, index: i32| s.ld::<u32>(pa(gpr, i64::from(index), 4));
        let (taken, target) = match branch.condition {
            Condition::Always => (true, record.a as u32),
            Condition::Register => (
                true,
                reg(self, if record.op == 5 { record.b } else { record.a }),
            ),
            Condition::Equal => (reg(self, record.a) == reg(self, record.b), record.c as u32),
            Condition::NotEqual => (reg(self, record.a) != reg(self, record.b), record.c as u32),
            Condition::AtLeastZero => (reg(self, record.a) as i32 >= 0, record.b as u32),
            Condition::BelowZero => ((reg(self, record.a) as i32) < 0, record.b as u32),
            Condition::AtMostZero => (reg(self, record.a) as i32 <= 0, record.b as u32),
            Condition::AboveZero => (reg(self, record.a) as i32 > 0, record.b as u32),
        };
        // jalr writes rd before it reads rs (`PsxInterpreterRunStep` case 5).
        let n = block.records.len();
        let branch_pc = pc0.wrapping_add(4 * (n as i32 + 1));
        let mut target = target;
        if let Some(link) = branch.link
            && (taken || !branch.link_when_taken)
        {
            self.st::<u32>(
                pa(gpr, i64::from(link), 4),
                branch_pc.wrapping_add(8) as u32,
            );
            if record.op == 5 {
                target = reg(self, record.b);
            }
        }
        if taken {
            // `PsxInterpreterRunSetBranch`'s target word; its flag is set and
            // cleared again before anything reads it.
            self.st::<u32>(pa(ctx.wrapping_add(11724), bank, 4), target);
        }
        self.run_record(a1, gpr, &branch.delay);
        let n = n + 2;
        self.st::<i32>(thread.wrapping_add(8), pc0.wrapping_add(4 * n as i32));
        self.st::<u64>(thread.wrapping_add(0x10), first.wrapping_add(16 * n as u64));
        if taken {
            self.interpreter_branch_to(a1, target);
        }
    }
}
