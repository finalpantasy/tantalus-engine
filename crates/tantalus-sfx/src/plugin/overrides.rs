//! Hand-written Rust for the hottest translated functions.
//!
//! `cs2rs` reads this file: for every `fn X__override` here it emits the
//! translated `X` as `X__generated` and makes `X` a switch between the two
//! on [`Plugin::overrides`] (bit [`bit::X`]), so a regenerate keeps these and
//! each one can be turned off to compare (`tests/overrides.rs`). Every
//! override must give the generated function's results exactly, memory
//! included: the A/B test compares every frame's primitives, every host call
//! and the final memory, and the oracle sweep (`--test plugin sweep`) runs
//! with all of them on. Picked by `tests/profile.rs` (feature `instrument`).

#![allow(non_snake_case, non_upper_case_globals)]

use super::rt::*;

/// One bit per override, for [`Plugin::overrides`].
pub mod bit {
    pub const PsxAddrMapperMap: u64 = 1 << 0;
    pub const PsxClearOTagR: u64 = 1 << 1;
    pub const PsxInterpreterRun: u64 = 1 << 2;
    /// Not a translated function: the `PsxInterpreterRun` override runs the
    /// scripts as translated blocks (`super::super::blocks`). Needs
    /// [`PsxInterpreterRun`].
    pub const ScriptBlocks: u64 = 1 << 3;
}

/// Every override by name, for the A/B test and the profile.
pub const BITS: &[(&str, u64)] = &[
    ("PsxAddrMapperMap", bit::PsxAddrMapperMap),
    ("PsxClearOTagR", bit::PsxClearOTagR),
    ("PsxInterpreterRun", bit::PsxInterpreterRun),
    ("ScriptBlocks", bit::PsxInterpreterRun | bit::ScriptBlocks),
];

/// Every override on: what the runtime uses.
pub const ALL: u64 = u64::MAX;

/// `PsxVirtualAddrMapper64`: 254 entries of 32 bytes, then the count.
const MAPPER_COUNT: u64 = 8128;
/// The default mapper (`unk_180576A10`).
const MAPPER: u64 = 0x1_8057_6A10;

/// The window of `entries` (the mapper's first `count` entries) that holds
/// `address`: the used entry with the nearest start at or below it, the first
/// on a tie, as `PsxAddrMapperMap`'s scan picks it.
fn best_window(entries: &[u8], address: u64) -> Option<usize> {
    let mut best = None;
    let mut best_distance = 0x30_0000u64;
    for (i, entry) in entries.chunks_exact(32).enumerate() {
        if entry[0] == 0 {
            continue;
        }
        let start = u64::from_le_bytes(entry[16..24].try_into().unwrap());
        let end = u64::from_le_bytes(entry[24..32].try_into().unwrap());
        if address >= start && address < end && best_distance > address.wrapping_sub(start) {
            best_distance = address.wrapping_sub(start);
            best = Some(i);
        }
    }
    best
}

/// `Encode` (`u0002_PsxClearOTagR.cs`) over the entry bytes.
fn encode(entries: &[u8], ram_host_base: u64, index: usize, address: u64) -> u32 {
    if index == 0x80 {
        return (address as u32).wrapping_sub(ram_host_base as u32) | 0x8000_0000;
    }
    let base = u64::from_le_bytes(entries[32 * index + 8..32 * index + 16].try_into().unwrap());
    ((index as u32) << 24) | 0xC0_0000 | (address as u32).wrapping_sub(base as u32)
}

impl Plugin {
    /// `PsxAddrMapperMap` (`u0002_PsxClearOTagR.cs`): the PSX address of host
    /// `address` in the window that holds it. The translation loads three
    /// fields per entry through the memory model; this scans the table's
    /// bytes once. The null address and a new window (no entry holds the
    /// address) stay on the translation.
    pub fn PsxAddrMapperMap__override(
        &mut self,
        mapper: u64,
        address: u64,
        unsignedCountGrow: bool,
    ) -> u32 {
        sfx_fn!(self, "PsxAddrMapperMap", mapper, address, unsignedCountGrow);
        let count = self.ld::<i32>(mapper.wrapping_add(MAPPER_COUNT));
        if address != 0
            && count > 0
            && let Ok(entries) = self.m.bytes(mapper, 32 * count as usize)
            && let Some(best) = best_window(entries, address)
        {
            return self.Encode(mapper, mapper, best as i32, address);
        }
        self.PsxAddrMapperMap__generated(mapper, address, unsignedCountGrow)
    }

    /// `PsxClearOTagR` (`u0002_PsxClearOTagR.cs`): links the 4,096-word
    /// ordering table at `a1` from its end, each word to the PSX address of
    /// the one before it, and ends it with `0xFFFFFF`. The translation maps
    /// every slot through `PsxAddrMapperMap`; this scans the mapper's entries
    /// once per slot from one read of the table and writes the links in one
    /// go. When a slot is in no window (mapping it registers one) the whole
    /// call stays on the translation (the scan has no side effects).
    pub fn PsxClearOTagR__override(&mut self, a1: u64) -> u64 {
        sfx_fn!(self, "PsxClearOTagR", a1);
        let count = self.ld::<i32>(MAPPER + MAPPER_COUNT);
        let ram_host_base = self.ld::<u64>(MAPPER + 8144);
        let links = if count > 0 {
            self.m
                .bytes(MAPPER, 32 * count as usize)
                .ok()
                .and_then(|entries| {
                    let mut links = vec![0u32; 0xFFF];
                    for i in (0..0xFFFusize).rev() {
                        let slot = a1.wrapping_add(4 * i as u64);
                        if slot == 0 {
                            return None;
                        }
                        let best = best_window(entries, slot)?;
                        links[i] = encode(entries, ram_host_base, best, slot) & 0xFF_FFFF;
                    }
                    Some(links)
                })
        } else {
            None
        };
        let Some(links) = links else {
            return self.PsxClearOTagR__generated(a1);
        };
        let mut bytes = Vec::with_capacity(4 * 0x1000);
        bytes.extend_from_slice(&0xFF_FFFFu32.to_le_bytes());
        for link in links {
            bytes.extend_from_slice(&link.to_le_bytes());
        }
        if self.m.write_bytes(a1, &bytes).is_err() {
            return self.PsxClearOTagR__generated(a1);
        }
        a1
    }

    /// `PsxInterpreterRun` (`u0106e_PsxInterpreterRun.cs`): runs the current
    /// bank's decoded records until its pc goes negative. The same loop as
    /// the translation, with the common opcodes (shifts, ALU, immediates,
    /// loads and stores, jumps and branches: all but the multiply and
    /// divide, GTE, coprocessor and `break` records) and the delayed branch
    /// done here instead of through `PsxInterpreterRunStep` and its helpers.
    /// The rest go to the translated step. Every load and store of the
    /// interpreter's state (pc, record pointer, registers, branch slot) is
    /// the translation's, in the same order, so a native call sees the same
    /// memory.
    pub fn PsxInterpreterRun__override(&mut self, a1: i64) -> i64 {
        sfx_fn!(self, "PsxInterpreterRun", a1);
        let ctx = a1 as u64;
        let mut bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
        // The register bank of the bank current on entry, as the original
        // keeps it for the whole run.
        let gpr = ctx.wrapping_add(3224).wrapping_add((bank << 7) as u64);
        loop {
            let thread = ctx.wrapping_add(0xC30).wrapping_add((bank << 6) as u64);
            // A block of records at once, unless a branch is pending (the
            // record is a delay slot the interpreter ran the branch of).
            if self.overrides & bit::ScriptBlocks != 0
                && self.ld::<u8>(ctx.wrapping_add(11720).wrapping_add(bank as u64)) == 0
            {
                let insn = self.ld::<u64>(thread.wrapping_add(0x10));
                let block = self.script_block(insn);
                if !block.is_empty() {
                    self.run_script_block(a1, gpr, bank, thread, &block);
                    bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
                    let thread = ctx.wrapping_add(0xC30).wrapping_add((bank << 6) as u64);
                    if self.ld::<i32>(thread.wrapping_add(8)) < 0 {
                        return bank << 6;
                    }
                    continue;
                }
            }
            let insn = self.ld::<u64>(thread.wrapping_add(0x10));
            let pc = self.ld::<i32>(thread.wrapping_add(8)).wrapping_add(4);
            self.st::<i32>(thread.wrapping_add(8), pc);
            self.st::<u64>(thread.wrapping_add(0x10), insn.wrapping_add(0x10));
            let record: [u8; 16] = match self.m.bytes(insn, 16) {
                Ok(bytes) => bytes.try_into().unwrap(),
                Err(fault) => panic!("read fault at {:#x}", fault.0),
            };
            let op = u16::from_le_bytes([record[0], record[1]]);
            let a = i32::from_le_bytes(record[4..8].try_into().unwrap());
            let b = i32::from_le_bytes(record[8..12].try_into().unwrap());
            let c = i32::from_le_bytes(record[12..16].try_into().unwrap());
            if !self.interpreter_step(a1, gpr, insn, op, a, b, c) {
                self.PsxInterpreterRunStep(a1, gpr, insn);
            }
            if self.ld::<u16>(insn.wrapping_add(2)) == 0 {
                self.interpreter_take_branch(a1);
            }
            bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
            let thread = ctx.wrapping_add(0xC30).wrapping_add((bank << 6) as u64);
            if self.ld::<i32>(thread.wrapping_add(8)) < 0 {
                return bank << 6;
            }
        }
    }

    /// Register `index` of the bank at `r`.
    #[inline(always)]
    fn reg(&self, r: u64, index: i32) -> u32 {
        self.ld::<u32>(pa(r, i64::from(index), 4))
    }

    #[inline(always)]
    fn set_reg(&mut self, r: u64, index: i32, value: u32) {
        self.st::<u32>(pa(r, i64::from(index), 4), value);
    }

    /// `PsxInterpreterRunMem`: the host address of `base + offset`.
    #[inline(always)]
    fn interpreter_address(&mut self, ctx: u64, offset: i32, base: u32) -> u64 {
        let mapper = self.ld::<u64>(ctx.wrapping_add(3480));
        let psx = base.wrapping_add(offset as u32);
        self.PsxAddrToPtr(mapper as i64, psx) as u64
    }

    /// `PsxInterpreterRunSetBranch`.
    #[inline(always)]
    fn interpreter_set_branch(&mut self, ctx: u64, target: u32) {
        let bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
        self.st::<u8>(ctx.wrapping_add(11720).wrapping_add(bank as u64), 1);
        self.st::<u32>(pa(ctx.wrapping_add(11724), bank, 4), target);
    }

    /// `PsxInterpreterRunLink`: the return address (pc + 8).
    #[inline(always)]
    fn interpreter_link(&self, ctx: u64) -> u32 {
        let bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
        let thread = ctx.wrapping_add(0xC30).wrapping_add((bank << 6) as u64);
        self.ld::<i32>(thread.wrapping_add(8)).wrapping_add(8) as u32
    }

    /// `PsxInterpreterRunTakeBranch`: takes the pending branch of the
    /// current bank (a native call for a target with top byte 0xFF, an
    /// absolute address inside the bank's code block for other targets with
    /// bit 31 set, else a code offset).
    #[inline(always)]
    fn interpreter_take_branch(&mut self, a1: i64) {
        let ctx = a1 as u64;
        let bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
        let pending = ctx.wrapping_add(11720).wrapping_add(bank as u64);
        if self.ld::<u8>(pending) == 0 {
            return;
        }
        let target = self.ld::<u32>(pa(ctx.wrapping_add(11724), bank, 4));
        self.st::<u8>(pending, 0);
        self.interpreter_branch_to(a1, target);
    }

    /// The rest of `PsxInterpreterRunTakeBranch`, once the pending flag is
    /// cleared: the native call or the jump to `target`.
    #[inline(always)]
    pub(super) fn interpreter_branch_to(&mut self, a1: i64, target: u32) {
        let ctx = a1 as u64;
        if target & 0xFF00_0000 == 0xFF00_0000 {
            let _ = self.SfxScriptDispatch(a1, (target & 0x3F_FFFF) as i32, 0);
        } else if target as i32 >= 0 {
            let bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
            self.PsxInterpreterRunJump(a1, bank, target);
        } else {
            let bank = i64::from(self.ld::<i32>(ctx.wrapping_add(3488)));
            let address = target & 0xFFF_FFFF;
            let block = self.ld::<u64>(pa(ctx.wrapping_add(3496), bank, 8));
            let start = self.ld::<u32>(block) & 0xFFF_FFFF;
            let offset = if address < start
                || address >= start.wrapping_add(self.ld::<u32>(block.wrapping_add(16)))
            {
                0
            } else {
                address.wrapping_sub(start)
            };
            self.PsxInterpreterRunJump(a1, bank, offset);
        }
    }

    /// One record of `PsxInterpreterRunStep` for the common opcodes; `false`
    /// (nothing done) for the others.
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub(super) fn interpreter_step(
        &mut self,
        a1: i64,
        r: u64,
        insn: u64,
        op: u16,
        a: i32,
        b: i32,
        c: i32,
    ) -> bool {
        let ctx = a1 as u64;
        // `rd = f(rs, rt)` and the like: nothing when the target is r0.
        macro_rules! set {
            ($value:expr) => {{
                if a != 0 {
                    let value = $value;
                    self.set_reg(r, a, value);
                }
            }};
        }
        macro_rules! load {
            ($t:ty) => {{
                if a != 0 {
                    let base = self.reg(r, c);
                    let at = self.interpreter_address(ctx, b, base);
                    let value = self.ld::<$t>(at) as u32;
                    self.set_reg(r, a, value);
                }
            }};
        }
        match op {
            0 => {}
            1 => set!(self.reg(r, b).wrapping_shl(c as u32)),
            2 => set!((self.reg(r, b) as i32).wrapping_shr(c as u32) as u32),
            3 => set!(self.reg(r, b).wrapping_shr(c as u32)),
            4 => set!(self.reg(r, b)),
            5 => {
                set!(self.interpreter_link(ctx));
                let target = self.reg(r, b);
                self.interpreter_set_branch(ctx, target);
            }
            6 => {
                let target = self.reg(r, a);
                self.interpreter_set_branch(ctx, target);
            }
            0x0F | 0x10 => set!(self.reg(r, b).wrapping_add(self.reg(r, c))),
            0x11 => set!(self.reg(r, b) & self.reg(r, c)),
            0x12 => set!(self.reg(r, b) ^ self.reg(r, c)),
            0x13 => set!(self.reg(r, b).wrapping_shr(self.reg(r, c))),
            0x14 | 0x15 => set!(self.reg(r, b).wrapping_sub(self.reg(r, c))),
            0x16 => set!(!(self.reg(r, b) | self.reg(r, c))),
            0x17 => set!(self.reg(r, b) | self.reg(r, c)),
            0x18 => set!(self.reg(r, b).wrapping_shl(self.reg(r, c))),
            0x19 => set!(u32::from((self.reg(r, b) as i32) < (self.reg(r, c) as i32))),
            0x1A => set!(u32::from(self.reg(r, b) < self.reg(r, c))),
            0x1B => set!((self.reg(r, b) as i32).wrapping_shr(self.reg(r, c)) as u32),
            0x1C | 0x1D => set!(self.reg(r, b).wrapping_add(c as u32)),
            0x1E => set!(u32::from((self.reg(r, b) as i32) < c)),
            0x1F => set!(u32::from(self.reg(r, b) < c as u32)),
            0x20 => set!(self.reg(r, b) & c as u32),
            0x21 => set!(self.reg(r, b) | c as u32),
            0x22 => set!(self.reg(r, b) ^ c as u32),
            0x23 => set!(b as u32),
            0x24 => set!(u32::from(self.ld::<u16>(insn.wrapping_add(8)))),
            0x25 => set!((b as u32).wrapping_shl(16)),
            0x26 => load!(i8),
            0x27 => load!(i16),
            0x28 | 0x29 | 0x2C => load!(u32),
            0x2A => load!(u8),
            0x2B => load!(u16),
            0x2D => {
                let base = self.reg(r, c);
                let at = self.interpreter_address(ctx, b, base);
                let value = self.reg(r, a) as u8;
                self.st::<u8>(at, value);
            }
            0x2E => {
                let base = self.reg(r, c);
                let at = self.interpreter_address(ctx, b, base);
                let value = self.reg(r, a) as u16 as i16;
                self.st::<i16>(at, value);
            }
            0x2F..=0x31 => {
                let base = self.reg(r, c);
                let at = self.interpreter_address(ctx, b, base);
                let value = self.reg(r, a) as i32;
                self.st::<i32>(at, value);
            }
            0x32 | 0x3C => self.interpreter_set_branch(ctx, a as u32),
            0x33 => {
                let link = self.interpreter_link(ctx);
                self.set_reg(r, 31, link);
                self.interpreter_set_branch(ctx, a as u32);
            }
            0x34 => {
                if self.reg(r, a) == self.reg(r, b) {
                    self.interpreter_set_branch(ctx, c as u32);
                }
            }
            0x35 => {
                if self.reg(r, a) != self.reg(r, b) {
                    self.interpreter_set_branch(ctx, c as u32);
                }
            }
            0x36 => {
                if self.reg(r, a) as i32 >= 0 {
                    self.interpreter_set_branch(ctx, b as u32);
                }
            }
            0x37 => {
                if (self.reg(r, a) as i32) < 0 {
                    self.interpreter_set_branch(ctx, b as u32);
                }
            }
            0x38 => {
                if (self.reg(r, a) as i32) < 0 {
                    let link = self.interpreter_link(ctx);
                    self.set_reg(r, 31, link);
                    self.interpreter_set_branch(ctx, b as u32);
                }
            }
            0x39 => {
                if self.reg(r, a) as i32 >= 0 {
                    let link = self.interpreter_link(ctx);
                    self.set_reg(r, 31, link);
                    self.interpreter_set_branch(ctx, b as u32);
                }
            }
            0x3A => {
                if self.reg(r, a) as i32 <= 0 {
                    self.interpreter_set_branch(ctx, b as u32);
                }
            }
            0x3B => {
                if self.reg(r, a) as i32 > 0 {
                    self.interpreter_set_branch(ctx, b as u32);
                }
            }
            _ => return false,
        }
        #[cfg(feature = "instrument")]
        super::instrument::opcode(op);
        true
    }
}
