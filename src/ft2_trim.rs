//! The Trim screen (port of `ft2_trim.c`): removing unused patterns,
//! instruments, samples, channels and sample data after loops, converting
//! samples to 8-bit, and calculating the .xm size before/after.
//!
//! Differences from the C (see C_BUGS.md):
//! - removing unused patterns renumbered the order list through a table that
//!   only covers the patterns up to the last non-empty one; an order entry
//!   pointing at an empty pattern above that got a stale value (usually
//!   pattern 0). Those entries are now kept as they are.
//! - converting a sample to 8-bit kept its 16-bit sized buffer.
//! - if the trim thread couldn't copy the instruments, audio stayed paused
//!   and the mouse busy; the thread now finishes normally after the message.

#![allow(non_upper_case_globals, non_snake_case, static_mut_refs, clippy::missing_safety_doc)]

use std::ffi::{c_char, c_void, CString};
use std::ptr::{addr_of_mut, null_mut, write_volatile};

use crate::ft2_pattern_ed::{checkMarkLimits, exitPatternEditorExtended};
use crate::ft2_audio::{pauseAudio, resumeAudio};
use crate::ft2_draw::{drawFramework, textOut, textOutShadow, textWidth, FRAMEWORK_TYPE1, PAL_DSKTOP2, PAL_FORGRND};
use crate::ft2_mouse::{mouseAnimOff, mouseAnimOn, setMouseBusy};
use crate::ft2_replayer::{
    freeInstr, getUsedSamples, instr, pattern, patternEmpty, patternNumRows, setSongModifiedFlag, setSongPos, song, Instr,
    Note, Sample, DONT_RESET_SONG_TICK, LOOP_DISABLED, MAX_CHANNELS, MAX_INST, MAX_PATTERNS, SAMPLE_16BIT, TRACK_WIDTH,
};
use crate::ft2_structs::{cursor, editor, ui};
use crate::scopes::ft2_scopes::drawScopeFramework;
use crate::widgets::checkboxes::{checkBoxes, hideCheckBox, showCheckBox};
use crate::widgets::gui::{hideTopScreen, showBottomScreen, showTopScreen, DONT_RESTORE_SCREENS};
use crate::widgets::pushbuttons::{hidePushButton, showPushButton};
use crate::widgets::scrollbars::{setScrollBarPos, SB_CHAN_SCROLL};
use crate::widgets::sysreqs::{okBox, okBoxThreadSafe};
use crate::widgets::textboxes::updateTextBoxPointers;

/// Widget IDs (ft2_checkboxes.h, ft2_pushbuttons.h)
pub mod ids {
    pub const CB_TRIM_PATT: u16 = 29;
    pub const CB_TRIM_INST: u16 = 30;
    pub const CB_TRIM_SAMP: u16 = 31;
    pub const CB_TRIM_CHAN: u16 = 32;
    pub const CB_TRIM_SMPD: u16 = 33;
    pub const CB_TRIM_CONV: u16 = 34;
    pub const PB_TRIM_CALC: u16 = 229;
    pub const PB_TRIM_TRIM: u16 = 230;
}
use ids::*;
use crate::ft2_sample_ed::{fixSample, freeSmpData, reallocateSmpData, unfixSample, updateSampleEditorSample};

const RESTORE_SCREENS: bool = true;
const TRIGGER_CALLBACK: bool = true;

// sizes in the .xm file
const XM_HDR_SIZE: i64 = 336; // xmHdr_t
const XM_PAT_HDR_SIZE: i64 = 9; // xmPatHdr_t
const XM_SMP_HDR_SIZE: i64 = 40; // xmSmpHdr_t
const INSTR_HEADER_SIZE: i64 = 263;

extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(p: *mut c_void);

    // not ported yet
}

type Name = [c_char; 22 + 1];

static mut tmpInstrName: [Name; 1 + MAX_INST] = [[0; 23]; 1 + MAX_INST];
static mut tmpInstName: [Name; MAX_INST] = [[0; 23]; MAX_INST];
static mut removePatt: bool = false;
static mut removeInst: bool = false;
static mut removeSamp: bool = false;
static mut removeChans: bool = false;
static mut removeSmpDataAfterLoop: bool = false;
static mut convSmpsTo8Bit: bool = false;
static mut instrUsed: [bool; MAX_INST] = [false; MAX_INST];
static mut instrOrder: [u8; MAX_INST] = [0; MAX_INST];
static mut pattUsed: [bool; MAX_PATTERNS] = [false; MAX_PATTERNS];
static mut pattOrder: [u8; MAX_PATTERNS] = [0; MAX_PATTERNS];
static mut oldPattLens: [i16; MAX_PATTERNS] = [0; MAX_PATTERNS];
static mut tmpPattLens: [i16; MAX_PATTERNS] = [0; MAX_PATTERNS];
static mut xmSize64: i64 = -1;
static mut xmAfterTrimSize64: i64 = -1;
static mut spaceSaved64: i64 = -1;
static mut oldPatts: [*mut Note; MAX_PATTERNS] = [null_mut(); MAX_PATTERNS];
static mut tmpPatt: [*mut Note; MAX_PATTERNS] = [null_mut(); MAX_PATTERNS];
/// tmpInstr[x] = copy of instr[x] for the "after trim" size calculation
/// (the samples' data is shared with the real instruments)
static mut tmpInstr: [*mut Instr; 1 + MAX_INST] = [null_mut(); 1 + MAX_INST];
static mut tmpInst: [*mut Instr; MAX_INST] = [null_mut(); MAX_INST];

/// `strcpy()` into a zeroed name.
fn copy_name(dst: &mut Name, src: &Name) {
    for (d, &s) in dst.iter_mut().zip(src.iter()) {
        *d = s;
        if s == 0 {
            break;
        }
    }
}

unsafe fn freeTmpInstruments() {
    for p in tmpInstr.iter_mut() {
        if !p.is_null() {
            // don't free samples, as the pointers are shared with main instruments...
            free(*p as *mut c_void);
            *p = null_mut();
        }
    }
}

unsafe fn setTmpInstruments() -> bool {
    freeTmpInstruments();

    for i in 0..=MAX_INST {
        if !instr[i].is_null() {
            tmpInstr[i] = malloc(std::mem::size_of::<Instr>()) as *mut Instr;
            if tmpInstr[i].is_null() {
                freeTmpInstruments();
                return false;
            }

            *tmpInstr[i] = *instr[i];
        }
    }

    true
}

unsafe fn remapInstrInSong(src: u8, dst: u8, ap: i32) {
    for i in 0..ap.max(0) as usize {
        let pattPtr = pattern[i];
        if pattPtr.is_null() {
            continue;
        }

        let readLen = (patternNumRows[i] as i32 * MAX_CHANNELS as i32).max(0) as usize;
        for p in std::slice::from_raw_parts_mut(pattPtr, readLen) {
            if p.instr == src {
                p.instr = dst;
            }
        }
    }
}

unsafe fn getUsedTempSamples(insNum: u16) -> i16 {
    let ins = tmpInstr[insNum as usize];
    if ins.is_null() {
        return 0;
    }

    let mut i: i16 = 16 - 1;
    while i >= 0 && (*ins).smp[i as usize].dataPtr.is_null() && (*ins).smp[i as usize].name[0] == 0 {
        i -= 1;
    }

    // Yes, 'i' can be -1 here, and will be set to at least 0 because of the
    // note->sample table values. Possibly an FT2 bug...
    for &n in (*ins).note2SampleLUT.iter() {
        if n as i16 > i {
            i = n as i16;
        }
    }

    i + 1
}

/// The size of a sample's data in the .xm file.
unsafe fn sampleDataSize(s: &Sample) -> i64 {
    if !s.dataPtr.is_null() && s.length > 0 {
        if s.flags & SAMPLE_16BIT != 0 {
            (s.length << 1) as i64
        } else {
            s.length as i64
        }
    } else {
        0
    }
}

/// The size of an instrument (with `a` samples) in the .xm file.
unsafe fn instrSize(ins: *const Instr, a: i16) -> i64 {
    let mut size = if a > 0 { INSTR_HEADER_SIZE + (a as i64 * XM_SMP_HDR_SIZE) } else { 22 + 11 };
    for k in 0..a.max(0) as usize {
        size += sampleDataSize(&(*ins).smp[k]);
    }
    size
}

unsafe fn getTempInsAndSmpSize() -> i64 {
    let mut ai = MAX_INST as i16;
    while ai > 0 && getUsedTempSamples(ai as u16) == 0 && tmpInstrName[ai as usize][0] == 0 {
        ai -= 1;
    }

    // count instrument and sample data size in song
    let mut currSize64 = 0;
    for i in 1..=ai {
        let j = if tmpInstr[i as usize].is_null() { 0 } else { i as usize };
        currSize64 += instrSize(tmpInstr[j], getUsedTempSamples(i as u16));
    }

    currSize64
}

unsafe fn wipeInstrUnused(testWipeSize: bool, ai: &mut i16, ap: i32, antChn: i32) {
    let numInsts = (*ai).max(0) as usize;

    // calculate what instruments are used
    instrUsed[..numInsts].fill(false);
    for i in 0..ap.max(0) as usize {
        let (p, numRows) = if testWipeSize { (tmpPatt[i], tmpPattLens[i]) } else { (pattern[i], patternNumRows[i]) };
        if p.is_null() {
            continue;
        }

        for j in 0..numRows.max(0) as usize {
            for k in 0..antChn.max(0) as usize {
                let ins = (*p.add((j * MAX_CHANNELS) + k)).instr;
                if ins > 0 && ins as usize <= MAX_INST {
                    instrUsed[ins as usize - 1] = true;
                }
            }
        }
    }

    let mut instToDel = 0;
    let mut newInst: u8 = 0;
    let mut newNumInsts: i16 = 0;

    instrOrder[..numInsts].fill(0);
    for i in 0..numInsts {
        if instrUsed[i] {
            newNumInsts += 1;
            instrOrder[i] = newInst;
            newInst = newInst.wrapping_add(1);
        } else {
            instToDel += 1;
        }
    }

    if instToDel == 0 {
        return;
    }

    if testWipeSize {
        for i in 0..numInsts {
            if !instrUsed[i] && !tmpInstr[1 + i].is_null() {
                free(tmpInstr[1 + i] as *mut c_void);
                tmpInstr[1 + i] = null_mut();
            }
        }

        // relocate instruments

        tmpInstName.copy_from_slice(&tmpInstrName[1..]);
        tmpInst.copy_from_slice(&tmpInstr[1..]);

        tmpInstr[1..1 + numInsts].fill(null_mut());
        tmpInstrName[1..1 + numInsts].fill([0; 23]);

        for i in 0..numInsts {
            if instrUsed[i] {
                let newInst = instrOrder[i] as usize;
                tmpInstr[1 + newInst] = tmpInst[i];
                copy_name(&mut tmpInstrName[1 + newInst], &tmpInstName[i]);
            }
        }

        *ai = newNumInsts;
        return;
    }

    // clear unused instruments
    for (i, &used) in instrUsed[..numInsts].iter().enumerate() {
        if !used {
            freeInstr(1 + i as i32);
        }
    }

    // relocate instruments

    tmpInstName.copy_from_slice(&song.instrName[1..]);
    tmpInst.copy_from_slice(&instr[1..1 + MAX_INST]);

    instr[1..1 + numInsts].fill(null_mut());
    song.instrName[1..1 + numInsts].fill([0; 23]);

    for i in 0..numInsts {
        if instrUsed[i] {
            let newInst = instrOrder[i];
            remapInstrInSong(1 + i as u8, 1 + newInst, ap);

            instr[1 + newInst as usize] = tmpInst[i];
            copy_name(&mut song.instrName[1 + newInst as usize], &tmpInstName[i]);
        }
    }

    *ai = newNumInsts;

    setTmpInstruments();
}

unsafe fn wipePattsUnused(testWipeSize: bool, ap: &mut i16) {
    let usedPatts = (*ap).max(0) as usize;
    pattUsed[..usedPatts].fill(false);

    let mut newUsedPatts: usize = 0;
    for &o in song.orders.iter().take(song.songLength as usize) {
        let newPatt = o as usize;
        if newPatt < usedPatts && !pattUsed[newPatt] {
            pattUsed[newPatt] = true;
            newUsedPatts += 1;
        }
    }

    if newUsedPatts == 0 || newUsedPatts == usedPatts {
        return; // nothing to do!
    }

    let mut newPatt: u8 = 0;
    pattOrder[..usedPatts].fill(0);
    for i in 0..usedPatts {
        if pattUsed[i] {
            pattOrder[i] = newPatt;
            newPatt = newPatt.wrapping_add(1);
        }
    }

    let (p, pLens): (&mut [*mut Note; MAX_PATTERNS], &mut [i16; MAX_PATTERNS]) =
        if testWipeSize { (&mut *addr_of_mut!(tmpPatt), &mut *addr_of_mut!(tmpPattLens)) } else { (&mut *addr_of_mut!(pattern), &mut *addr_of_mut!(patternNumRows)) };

    oldPatts[..usedPatts].copy_from_slice(&p[..usedPatts]);
    oldPattLens[..usedPatts].copy_from_slice(&pLens[..usedPatts]);
    p[..usedPatts].fill(null_mut());
    pLens[..usedPatts].fill(0);

    // relocate patterns
    for i in 0..usedPatts {
        if !pattUsed[i] {
            if !testWipeSize && !oldPatts[i].is_null() {
                free(oldPatts[i] as *mut c_void);
                oldPatts[i] = null_mut();
            }
        } else {
            let newPatt = pattOrder[i] as usize;
            p[newPatt] = oldPatts[i];
            pLens[newPatt] = oldPattLens[i];
        }
    }

    if !testWipeSize {
        for i in 0..MAX_PATTERNS {
            if pattern[i].is_null() {
                patternNumRows[i] = 64;
            }
        }

        // reorder order list (and clear unused entries)
        let songLength = song.songLength as usize;
        for (i, o) in song.orders.iter_mut().enumerate() {
            if i < songLength {
                // (entries past the patterns that were looked at are empty
                // patterns that stay where they are; the C mapped them
                // through stale pattOrder[] entries)
                if (*o as usize) < usedPatts {
                    *o = pattOrder[*o as usize];
                }
            } else {
                *o = 0;
            }
        }
    }

    *ap = newUsedPatts as i16;
}

/// The instrument the trim functions work on for instrument `i` (the real
/// one or its copy; instrument 0 if it doesn't exist) and its number of
/// used samples.
unsafe fn insAndUsedSamples(testWipeSize: bool, i: i16) -> (*mut Instr, i16) {
    if testWipeSize {
        let k = if tmpInstr[i as usize].is_null() { 0 } else { i as usize };
        (tmpInstr[k], getUsedTempSamples(i as u16))
    } else {
        let k = if instr[i as usize].is_null() { 0 } else { i as usize };
        (instr[k], getUsedSamples(i))
    }
}

unsafe fn wipeSamplesUnused(testWipeSize: bool, ai: i16) {
    for i in 1..=ai {
        let (ins, l) = insAndUsedSamples(testWipeSize, i);
        if l <= 0 {
            continue;
        }
        let l = l as usize;

        let mut smpUsed = [false; 16];
        let mut smpOrder = [0u8; 16];

        for (j, used) in smpUsed[..l].iter_mut().enumerate() {
            // check if sample is referenced in instrument
            if (*ins).note2SampleLUT.iter().any(|&n| n as usize == j) {
                *used = true; // sample is used
            } else {
                // sample is unused
                let s = &mut (*ins).smp[j] as *mut Sample;
                if !(*s).dataPtr.is_null() && !testWipeSize {
                    freeSmpData(s);
                }

                std::ptr::write_bytes(s, 0, 1);
            }
        }

        // create re-order list
        let mut newSamp: u8 = 0;
        for j in 0..l {
            if smpUsed[j] {
                smpOrder[j] = newSamp;
                newSamp += 1;
            }
        }

        // re-order samples

        let tempSamples: Vec<Sample> = (&(*ins).smp)[..l].to_vec();
        std::ptr::write_bytes((*ins).smp.as_mut_ptr(), 0, l);

        for j in 0..l {
            if smpUsed[j] {
                (*ins).smp[smpOrder[j] as usize] = tempSamples[j];
            }
        }

        // re-order note->sample list
        for n in (*ins).note2SampleLUT.iter_mut() {
            let s = *n as usize;
            *n = if smpUsed[s] { smpOrder[s] } else { 0 };
        }
    }
}

unsafe fn wipeSmpDataAfterLoop(testWipeSize: bool, ai: i16) {
    for i in 1..=ai {
        let (ins, l) = insAndUsedSamples(testWipeSize, i);

        for j in 0..l.max(0) as usize {
            let s = &mut (*ins).smp[j] as *mut Sample;
            let sm = &mut *s;
            if !sm.dataPtr.is_null()
                && (sm.flags & 3) != LOOP_DISABLED
                && sm.length > 0
                && sm.length > sm.loopStart.wrapping_add(sm.loopLength)
            {
                if !testWipeSize {
                    unfixSample(s);
                }

                sm.length = sm.loopStart.wrapping_add(sm.loopLength);
                if !testWipeSize {
                    if sm.length <= 0 {
                        sm.length = 0;
                        freeSmpData(s);
                    } else {
                        reallocateSmpData(s, sm.length, sm.flags & SAMPLE_16BIT != 0);
                    }

                    fixSample(s);
                }
            }
        }
    }
}

unsafe fn convertSamplesTo8bit(testWipeSize: bool, ai: i16) {
    for i in 1..=ai {
        let (ins, k) = insAndUsedSamples(testWipeSize, i);

        for j in 0..k.max(0) as usize {
            let s = &mut (*ins).smp[j] as *mut Sample;
            let sm = &mut *s;
            if !sm.dataPtr.is_null() && sm.length > 0 && sm.flags & SAMPLE_16BIT != 0 {
                if testWipeSize {
                    sm.flags &= !SAMPLE_16BIT;
                } else {
                    unfixSample(s);

                    let src16 = sm.dataPtr as *const i16;
                    let dst8 = sm.dataPtr;
                    for a in 0..sm.length as usize {
                        *dst8.add(a) = (*src16.add(a) >> 8) as i8;
                    }

                    sm.flags &= !SAMPLE_16BIT;

                    // (the C kept the 16-bit sized buffer)
                    reallocateSmpData(s, sm.length, false);
                    fixSample(s);
                }
            }
        }
    }
}

/// The size of a pattern's packed data in the .xm file.
unsafe fn getPackedPattSize(p: *const Note, numRows: i32, antChn: i32) -> u16 {
    let mut totalPackLen: u16 = 0;
    for row in 0..numRows.max(0) as usize {
        for chn in 0..antChn.max(0) as usize {
            let n = &*p.add(row * MAX_CHANNELS + chn);
            let packed = 1 + (n.note > 0) as u16 + (n.instr > 0) as u16 + (n.vol > 0) as u16 + (n.efx > 0) as u16;
            if packed == 5 {
                // first four set: no packing needed, written as is
                totalPackLen = totalPackLen.wrapping_add(5);
            } else {
                totalPackLen = totalPackLen.wrapping_add(packed + (n.efxData > 0) as u16);
            }
        }
    }

    totalPackLen
}

unsafe fn tmpPatternEmpty(pattNum: u16, numChannels: i32) -> bool {
    let p = tmpPatt[pattNum as usize];
    if p.is_null() {
        return true;
    }

    let scanLen = (numChannels * std::mem::size_of::<Note>() as i32).max(0) as usize;
    let numRows = tmpPattLens[pattNum as usize].max(0) as usize;

    let base = p as *const u8;
    (0..numRows).all(|i| std::slice::from_raw_parts(base.add(i * TRACK_WIDTH), scanLen).iter().all(|&b| b == 0))
}

/// The number of patterns that would be saved (up to the last non-empty one).
fn countPatterns(empty: impl Fn(u16) -> bool) -> i16 {
    let mut ap = MAX_PATTERNS as i16;
    loop {
        if empty((ap - 1) as u16) {
            ap -= 1;
        } else {
            break;
        }
        if ap <= 0 {
            break;
        }
    }
    ap
}

/// The number of instruments that would be saved.
unsafe fn countInstruments() -> i16 {
    let mut ai = MAX_INST as i16;
    while ai > 0 && getUsedSamples(ai) == 0 && song.instrName[ai as usize][0] == 0 {
        ai -= 1;
    }
    ai
}

unsafe fn calculateXMSize() -> i64 {
    // count header size in song
    let mut currSize64 = XM_HDR_SIZE;

    // count number of patterns that would be saved
    let ap = countPatterns(|p| unsafe { patternEmpty(p) });

    // count number of instruments
    let ai = countInstruments();

    // count packed pattern data size in song
    for i in 0..ap {
        currSize64 += XM_PAT_HDR_SIZE;
        if !patternEmpty(i as u16) {
            currSize64 += getPackedPattSize(pattern[i as usize], patternNumRows[i as usize] as i32, song.numChannels) as i64;
        }
    }

    // count instrument and sample data size in song
    for i in 1..=ai {
        let j = if instr[i as usize].is_null() { 0 } else { i as usize };
        currSize64 += instrSize(instr[j], getUsedSamples(i));
    }

    currSize64
}

/// The highest used channel in the first `ap` patterns, made even and kept
/// within 2..`numChannels` (`None` if all are empty).
unsafe fn usedChannels(patts: &[*mut Note; MAX_PATTERNS], lens: &[i16; MAX_PATTERNS], ap: i16, numChannels: i32) -> Option<i32> {
    let mut highestChan: i32 = -1;
    for i in 0..ap.max(0) as usize {
        let pattPtr = patts[i];
        if pattPtr.is_null() {
            continue;
        }

        for j in 0..lens[i].max(0) as usize {
            for k in 0..numChannels.max(0) as usize {
                let p = &*pattPtr.add((j * MAX_CHANNELS) + k);
                if (p.note > 0 || p.instr > 0 || p.vol > 0 || p.efx > 0 || p.efxData > 0) && k as i32 > highestChan {
                    highestChan = k as i32;
                }
            }
        }
    }

    if highestChan < 0 {
        return None;
    }

    // make it an even number
    highestChan += 1;
    if highestChan & 1 != 0 {
        highestChan += 1;
    }

    // (C's CLAMP(): the high limit wins)
    let n = if highestChan > numChannels { numChannels } else { highestChan.max(2) };
    Some(n as u8 as i32)
}

unsafe fn calculateTrimSize() -> i64 {
    let mut numChannels = song.numChannels;
    let mut pattDataLen: i32 = 0;
    let mut newPattDataLen: i32 = 0;
    let mut bytes64: i64 = 0;
    let mut oldInstrSize64: i64 = 0;

    // copy over temp data
    tmpPatt = pattern;
    tmpPattLens = patternNumRows;
    tmpInstrName = song.instrName;

    if !setTmpInstruments() {
        okBox(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
        return 0;
    }

    // get current size of all instruments and their samples
    if removeInst || removeSamp || removeSmpDataAfterLoop || convSmpsTo8Bit {
        oldInstrSize64 = getTempInsAndSmpSize();
    }

    // count number of patterns that would be saved
    let mut ap = countPatterns(|p| unsafe { tmpPatternEmpty(p, numChannels) });

    // count number of instruments that would be saved
    let mut ai = MAX_INST as i16;
    while ai > 0 && getUsedTempSamples(ai as u16) == 0 && tmpInstrName[ai as usize][0] == 0 {
        ai -= 1;
    }

    // calculate "remove unused samples" size
    if removeSamp {
        wipeSamplesUnused(true, ai);
    }

    // calculate "remove sample data after loop" size
    if removeSmpDataAfterLoop {
        wipeSmpDataAfterLoop(true, ai);
    }

    // calculate "convert samples to 8-bit" size
    if convSmpsTo8Bit {
        convertSamplesTo8bit(true, ai);
    }

    // get old pattern data length
    if removeChans || removePatt {
        for i in 0..ap {
            pattDataLen += XM_PAT_HDR_SIZE as i32;
            if !tmpPatternEmpty(i as u16, numChannels) {
                pattDataLen += getPackedPattSize(tmpPatt[i as usize], tmpPattLens[i as usize] as i32, numChannels) as i32;
            }
        }
    }

    // calculate "remove unused channels" size
    if removeChans {
        // get real number of channels
        if let Some(n) = usedChannels(&tmpPatt, &tmpPattLens, ap, numChannels) {
            numChannels = n;
        }
    }

    // calculate "remove unused patterns" size
    if removePatt {
        wipePattsUnused(true, &mut ap);
    }

    // calculate new pattern data size
    if removeChans || removePatt {
        for i in 0..ap {
            newPattDataLen += XM_PAT_HDR_SIZE as i32;
            if !tmpPatternEmpty(i as u16, numChannels) {
                newPattDataLen += getPackedPattSize(tmpPatt[i as usize], tmpPattLens[i as usize] as i32, numChannels) as i32;
            }
        }

        if pattDataLen > newPattDataLen {
            bytes64 += (pattDataLen - newPattDataLen) as i64;
        }
    }

    // calculate "remove unused instruments" size
    if removeInst {
        wipeInstrUnused(true, &mut ai, ap as i32, numChannels);
    }

    // calculate new instruments and samples size
    if removeInst || removeSamp || removeSmpDataAfterLoop || convSmpsTo8Bit {
        let newInstrSize64 = getTempInsAndSmpSize();
        if oldInstrSize64 > newInstrSize64 {
            bytes64 += oldInstrSize64 - newInstrSize64;
        }
    }

    freeTmpInstruments();
    bytes64
}

/// The trim itself (run on its own thread; audio is paused).
unsafe fn trimThreadFunc() {
    if !setTmpInstruments() {
        okBoxThreadSafe(0, c"System message".as_ptr(), c"Not enough memory!".as_ptr(), None);
        // (the C returned here, leaving audio paused and the mouse busy)
        write_volatile(addr_of_mut!(editor.trimThreadWasDone), true);
        return;
    }

    // audio callback is not running now, so we're safe

    // count number of patterns
    let mut ap = countPatterns(|p| unsafe { patternEmpty(p) });

    // count number of instruments
    let mut ai = countInstruments();

    // remove unused samples
    if removeSamp {
        wipeSamplesUnused(false, ai);
    }

    // remove sample data after loop
    if removeSmpDataAfterLoop {
        wipeSmpDataAfterLoop(false, ai);
    }

    // convert samples to 8-bit
    if convSmpsTo8Bit {
        convertSamplesTo8bit(false, ai);
    }

    // removed unused channels
    if removeChans {
        // set new 'channels used' number
        if let Some(n) = usedChannels(&pattern, &patternNumRows, ap, song.numChannels) {
            song.numChannels = n;
        }

        // clear potentially unused channel data
        if song.numChannels < MAX_CHANNELS as i32 {
            let first = song.numChannels.max(0) as usize;
            for i in 0..MAX_PATTERNS {
                let p = pattern[i];
                if p.is_null() {
                    continue;
                }

                for j in 0..patternNumRows[i].max(0) as usize {
                    std::ptr::write_bytes(p.add((j * MAX_CHANNELS) + first), 0, MAX_CHANNELS - first);
                }
            }
        }
    }

    // clear unused patterns
    if removePatt {
        wipePattsUnused(false, &mut ap);
    }

    // remove unused instruments
    if removeInst {
        wipeInstrUnused(false, &mut ai, ap as i32, song.numChannels);
    }

    freeTmpInstruments();
    write_volatile(addr_of_mut!(editor.trimThreadWasDone), true);
}

#[no_mangle]
pub unsafe extern "C" fn trimThreadDone() {
    if removePatt {
        setSongPos(song.songPos, song.row, DONT_RESET_SONG_TICK);
    }

    if removeInst {
        editor.currVolEnvPoint = 0;
        editor.currPanEnvPoint = 0;
    }

    updateTextBoxPointers();

    hideTopScreen();
    showTopScreen(RESTORE_SCREENS);
    showBottomScreen();

    if removeChans {
        let lastOffset = song.numChannels - ui.numChannelsShown as i32;
        if ui.patternEditorShown && (ui.channelOffset as i32) > lastOffset {
            setScrollBarPos(SB_CHAN_SCROLL, lastOffset as u32, TRIGGER_CALLBACK);
        }

        if cursor.ch as i32 >= ui.channelOffset as i32 + ui.numChannelsShown as i32 {
            cursor.ch = (ui.channelOffset as i32 + ui.numChannelsShown as i32 - 1) as u8;
        }
    }

    checkMarkLimits();

    if removeSamp || convSmpsTo8Bit {
        updateSampleEditorSample();
    }

    pbTrimCalc();
    setSongModifiedFlag();
    resumeAudio();
    setMouseBusy(false);
}

/// A size as shown on the screen ("123", "12.3kB", "123MB", ...).
pub(crate) fn formatBytes(bytes: u64, roundUp: bool) -> String {
    if bytes == 0 {
        return "0".into();
    }

    let bytes = bytes % (1000u64 * 1024 * 1024 * 999); // wrap around gigabytes in case of overflow
    let scaled = |div: f64, unit: &str| {
        let d = bytes as f64 / div;
        if d < 100.0 {
            format!("{d:.1}{unit}")
        } else {
            format!("{}{unit}", if roundUp { d.ceil() as i32 } else { d as i32 })
        }
    };

    if bytes >= 1024u64 * 1024 * 1024 * 9 {
        scaled(1024.0 * 1024.0 * 1024.0, "GB")
    } else if bytes >= 1024 * 1024 * 9 {
        scaled(1024.0 * 1024.0, "MB")
    } else if bytes >= 1024 * 9 {
        scaled(1024.0, "kB")
    } else {
        format!("{}", bytes as i32)
    }
}

unsafe fn drawSize(y: u16, size: i64, roundUp: bool) {
    let text = if size > -1 { CString::new(formatBytes(size as u64, roundUp)).unwrap() } else { c"Unknown".into() };
    textOut(287u16.wrapping_sub(textWidth(text.as_ptr())), y, PAL_FORGRND, text.as_ptr());
}

#[no_mangle]
pub unsafe extern "C" fn drawTrimScreen() {
    drawFramework(0, 92, 136, 81, FRAMEWORK_TYPE1);
    drawFramework(136, 92, 155, 81, FRAMEWORK_TYPE1);

    let labels: [(u16, u16, &std::ffi::CStr); 10] = [
        (4, 95, c"What to remove:"),
        (19, 109, c"Unused patterns"),
        (19, 122, c"Unused instruments"),
        (19, 135, c"Unused samples"),
        (19, 148, c"Unused channels"),
        (19, 161, c"Smp. dat. after loop"),
        (155, 96, c"Conv. samples to 8-bit"),
        (140, 111, c".xm size before"),
        (140, 124, c".xm size after"),
        (140, 137, c"Bytes to save"),
    ];
    for (x, y, text) in labels {
        textOutShadow(x, y, PAL_FORGRND, PAL_DSKTOP2, text.as_ptr());
    }

    drawSize(111, xmSize64, true);
    drawSize(124, xmAfterTrimSize64, true);
    drawSize(137, spaceSaved64, false);

    for id in [CB_TRIM_PATT, CB_TRIM_INST, CB_TRIM_SAMP, CB_TRIM_CHAN, CB_TRIM_SMPD, CB_TRIM_CONV] {
        showCheckBox(id);
    }
    showPushButton(PB_TRIM_CALC);
    showPushButton(PB_TRIM_TRIM);
}

#[no_mangle]
pub unsafe extern "C" fn hideTrimScreen() {
    for id in [CB_TRIM_PATT, CB_TRIM_INST, CB_TRIM_SAMP, CB_TRIM_CHAN, CB_TRIM_SMPD, CB_TRIM_CONV] {
        hideCheckBox(id);
    }
    hidePushButton(PB_TRIM_CALC);
    hidePushButton(PB_TRIM_TRIM);

    ui.trimScreenShown = false;
    ui.scopesShown = true;
    drawScopeFramework();
}

#[no_mangle]
pub unsafe extern "C" fn showTrimScreen() {
    if ui.extendedPatternEditor {
        exitPatternEditorExtended();
    }

    hideTopScreen();
    showTopScreen(DONT_RESTORE_SCREENS);

    ui.trimScreenShown = true;
    ui.scopesShown = false;

    drawTrimScreen();
}

#[no_mangle]
pub unsafe extern "C" fn toggleTrimScreen() {
    if ui.trimScreenShown {
        hideTrimScreen();
    } else {
        showTrimScreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn setInitialTrimFlags() {
    removePatt = true;
    removeInst = true;
    removeSamp = true;
    removeChans = true;
    removeSmpDataAfterLoop = true;
    convSmpsTo8Bit = false;

    for id in [CB_TRIM_PATT, CB_TRIM_INST, CB_TRIM_SAMP, CB_TRIM_CHAN, CB_TRIM_SMPD] {
        checkBoxes[id as usize].checked = true;
    }
    checkBoxes[CB_TRIM_CONV as usize].checked = false;
}

#[no_mangle]
pub unsafe extern "C" fn cbTrimUnusedPatt() {
    removePatt ^= true;
}

#[no_mangle]
pub unsafe extern "C" fn cbTrimUnusedInst() {
    removeInst ^= true;
}

#[no_mangle]
pub unsafe extern "C" fn cbTrimUnusedSamp() {
    removeSamp ^= true;
}

#[no_mangle]
pub unsafe extern "C" fn cbTrimUnusedChans() {
    removeChans ^= true;
}

#[no_mangle]
pub unsafe extern "C" fn cbTrimUnusedSmpData() {
    removeSmpDataAfterLoop ^= true;
}

#[no_mangle]
pub unsafe extern "C" fn cbTrimSmpsTo8Bit() {
    convSmpsTo8Bit ^= true;
}

#[no_mangle]
pub unsafe extern "C" fn pbTrimCalc() {
    xmSize64 = calculateXMSize();
    spaceSaved64 = calculateTrimSize();

    xmAfterTrimSize64 = (xmSize64 - spaceSaved64).max(0);

    if ui.trimScreenShown {
        drawTrimScreen();
    }
}

#[no_mangle]
pub unsafe extern "C" fn pbTrimDoTrim() {
    if !removePatt && !removeInst && !removeSamp && !removeChans && !removeSmpDataAfterLoop && !convSmpsTo8Bit {
        return; // nothing to trim...
    }

    if okBox(
        2,
        c"System request".as_ptr(),
        c"Are you sure you want to trim the song? Making a backup of the song first is recommended.".as_ptr(),
        None,
    ) != 1
    {
        return;
    }

    mouseAnimOn();
    pauseAudio();

    let spawned = std::thread::Builder::new().name("trim thread".into()).spawn(|| unsafe { trimThreadFunc() });
    if spawned.is_err() {
        resumeAudio();
        mouseAnimOff();
    }
}

#[no_mangle]
pub unsafe extern "C" fn resetTrimSizes() {
    xmSize64 = -1;
    xmAfterTrimSize64 = -1;
    spaceSaved64 = -1;

    if ui.trimScreenShown {
        drawTrimScreen();
    }
}

/// The statics as text (same format as the reference group's ref_trimDump()).
#[cfg(test)]
pub(crate) unsafe fn test_dump() -> String {
    format!(
        "flags={}{}{}{}{}{} sizes={} {} {}",
        removePatt as u8,
        removeInst as u8,
        removeSamp as u8,
        removeChans as u8,
        removeSmpDataAfterLoop as u8,
        convSmpsTo8Bit as u8,
        xmSize64,
        xmAfterTrimSize64,
        spaceSaved64
    )
}
