//! The widget definition tables (port of `ft2_widget_tables.c`): every check
//! box, radio button, push button, scroll bar and text box, by its ID: its
//! position and size, captions, group or type, and callbacks. The rest of each
//! entry (state, visibility, scroll bar position, render buffers) starts at
//! zero and is set at run time.
//!
//! Generated from the C tables (preprocessed with the build's defines, so with
//! HAS_MIDI).
//! Windows has 8 more push buttons (the Disk Op drive letters, after
//! PB_DISKOP_PARENT, `PB_DRIVE_SHIFT`) and other Parent/Root captions.
//!
//! The callbacks keep the C functions' names.

#![allow(non_upper_case_globals, clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::ffi::{c_char, CStr};
use std::ptr::null_mut;

use super::checkboxes::{CheckBox, NUM_CHECKBOXES};
use super::pushbuttons::{PushButton, NUM_PUSHBUTTONS, PB_DRIVE_SHIFT};
use super::radiobuttons::{RadioButton, NUM_RADIOBUTTONS};
use super::scrollbars::{ScrollBar, NUM_SCROLLBARS};
use super::textboxes::{TextBox, NUM_TEXTBOXES};
use crate::ft2_about::{exitAboutScreen, showAboutScreen};
use crate::ft2_audioselector::{
    rescanAudioDevices, sbAudInputSetPos, sbAudOutputSetPos, scrollAudInputDevListDown, scrollAudInputDevListUp,
    scrollAudOutputDevListDown, scrollAudOutputDevListUp,
};
use crate::ft2_config::{
    cbAltPatternLayout, cbChangePattLenInsDel, cbConfigAccidential, cbConfigChanNums, cbConfigFramework,
    cbConfigHexCount, cbConfigLineColors, cbConfigPattStretch, cbConfigShowVolCol, cbConfigShowZeroes, cbConfigVolRamp,
    cbEnableCustomPointer, cbFileOverwriteWarn, cbFullScreen, cbKillNotesAtStop, cbMIDIEnable, cbMIDIRecAftert,
    cbMIDIRecAllChn, cbMIDIRecTransp, cbMIDIRecVelocity, cbMorePreciseBPM, cbMultiChanEdit, cbMultiChanKeyJazz,
    cbMultiChanRec, cbPattCutToBuff, cbPixelFilter, cbQuantization, cbRecKeyOff, cbSampCutToBuff, cbSoftwareMouse,
    cbStretchImage, cbToggleAutoSaveConfig, cbVsyncOff, configAmpDown, configAmpUp, configMasterVolDown,
    configMasterVolUp, configMIDIChnDown, configMIDIChnUp, configMIDISensDown, configMIDISensUp, configMIDITransDown,
    configMIDITransUp, configQuantizeDown, configQuantizeUp, exitConfigScreen, loadConfig2, rbConfigAudio,
    rbConfigAudio16Bit, rbConfigAudio32BitFloat, rbConfigAudio44kHz, rbConfigAudio48kHz, rbConfigAudio96kHz,
    rbConfigAudioBiggerLatency, rbConfigAudioInput44kHz, rbConfigAudioInput48kHz, rbConfigAudioInput96kHz,
    rbConfigAudioIntrpCubic, rbConfigAudioIntrpDisabled, rbConfigAudioIntrpLinear, rbConfigAudioIntrpQuadratic,
    rbConfigAudioIntrpSinc16, rbConfigAudioIntrpSinc8, rbConfigAudioMediumLatency, rbConfigAudioShorterLatency,
    rbConfigFontBold, rbConfigFontCapitals, rbConfigFontFuture, rbConfigFontLowerCase, rbConfigFreqSlidesAmiga,
    rbConfigFreqSlidesLinear, rbConfigLayout, rbConfigMidiInput, rbConfigMiscellaneous, rbConfigMouseAwful,
    rbConfigMouseBusyMrH, rbConfigMouseBusyVogue, rbConfigMouseNice, rbConfigMouseUgly, rbConfigMouseUsable,
    rbConfigPatt12Chans, rbConfigPatt4Chans, rbConfigPatt6Chans, rbConfigPatt8Chans, rbConfigScopeLined,
    rbConfigScopeStandard, rbFileSortExt, rbFileSortName, rbWinSize1x, rbWinSize2x, rbWinSize3x, rbWinSize4x,
    rbWinSizeAuto, resetConfig, saveConfig2, sbAmp, sbMasterVol, sbMIDISens, showConfigScreen,
};
use crate::ft2_diskop::{
    cbDiskOpAllFiles, pbDiskOpDelete, pbDiskOpExit, pbDiskOpListDown, pbDiskOpListUp, pbDiskOpMakeDir, pbDiskOpParent,
    pbDiskOpRefresh, pbDiskOpRename, pbDiskOpRoot, pbDiskOpSave, pbDiskOpSetPath, rbDiskOpInstr, rbDiskOpModSaveMod,
    rbDiskOpModSaveWav, rbDiskOpModSaveXm, rbDiskOpModule, rbDiskOpPattern, rbDiskOpSample, rbDiskOpSmpSaveIff,
    rbDiskOpSmpSaveRaw, rbDiskOpSmpSaveWav, rbDiskOpTrack, sbDiskOpSetPos, toggleDiskOpScreen,
};
use crate::ft2_edit::{
    blockTranspAllIns12Dn, blockTranspAllIns12Up, blockTranspAllInsDn, blockTranspAllInsUp, blockTranspCurIns12Dn,
    blockTranspCurIns12Up, blockTranspCurInsDn, blockTranspCurInsUp, pattTranspAllIns12Dn, pattTranspAllIns12Up,
    pattTranspAllInsDn, pattTranspAllInsUp, pattTranspCurIns12Dn, pattTranspCurIns12Up, pattTranspCurInsDn,
    pattTranspCurInsUp, remapBlock, remapPattern, remapSong, remapTrack, songTranspAllIns12Dn, songTranspAllIns12Up,
    songTranspAllInsDn, songTranspAllInsUp, songTranspCurIns12Dn, songTranspCurIns12Up, songTranspCurInsDn,
    songTranspCurInsUp, toggleCopyMask0, toggleCopyMask1, toggleCopyMask2, toggleCopyMask3, toggleCopyMask4,
    toggleCopyMaskEnable, togglePasteMask0, togglePasteMask1, togglePasteMask2, togglePasteMask3, togglePasteMask4,
    toggleTranspMask0, toggleTranspMask1, toggleTranspMask2, toggleTranspMask3, toggleTranspMask4,
    trackTranspAllIns12Dn, trackTranspAllIns12Up, trackTranspAllInsDn, trackTranspAllInsUp, trackTranspCurIns12Dn,
    trackTranspCurIns12Up, trackTranspCurInsDn, trackTranspCurInsUp,
};
use crate::ft2_help::{
    exitHelpScreen, helpScrollDown, helpScrollSetPos, helpScrollUp, rbHelpEffects, rbHelpFAQ, rbHelpFeatures,
    rbHelpHowToUseFT2, rbHelpKeybindings, rbHelpKnownBugs, showHelpScreen,
};
use crate::ft2_inst_ed::{
    cbInstMidiEnable, cbInstMuteComputer, cbPEnv, cbPEnvLoop, cbPEnvSus, cbVEnv, cbVEnvLoop, cbVEnvSus, copyInstr,
    exitInstEditor, fadeoutDown, fadeoutUp, ftuneDown, ftuneUp, midiBendDown, midiBendUp, midiChDown, midiChUp,
    midiPrgDown, midiPrgUp, panDown, panEnvAdd, panEnvDel, panEnvRepEDown, panEnvRepEUp, panEnvRepSDown, panEnvRepSUp,
    panEnvSusDown, panEnvSusUp, panPreDef1, panPreDef2, panPreDef3, panPreDef4, panPreDef5, panPreDef6, panUp,
    rbVibWaveRampDown, rbVibWaveRampUp, rbVibWaveSine, rbVibWaveSquare, relativeNoteDown, relativeNoteOctDown,
    relativeNoteOctUp, relativeNoteUp, sbMidiBendPos, sbMidiChPos, sbMidiPrgPos, setFadeoutScroll, setFinetuneScroll,
    setPanningScroll, setVibDepthScroll, setVibSpeedScroll, setVibSweepScroll, setVolumeScroll, toggleInstEditor,
    toggleInstEditorExt, vibDepthDown, vibDepthUp, vibSpeedDown, vibSpeedUp, vibSweepDown, vibSweepUp, volDown,
    volEnvAdd, volEnvDel, volEnvRepEDown, volEnvRepEUp, volEnvRepSDown, volEnvRepSUp, volEnvSusDown, volEnvSusUp,
    volPreDef1, volPreDef2, volPreDef3, volPreDef4, volPreDef5, volPreDef6, volUp, xchgInstr,
};
use crate::ft2_midi::{sbMidiInputSetPos, scrollMidiInputDevListDown, scrollMidiInputDevListUp};
use crate::ft2_nibbles::{
    nibblesExit, nibblesHelp, nibblesHighScore, nibblesPlay, nibblesSet1Player, nibblesSet2Players, nibblesSetAverage,
    nibblesSetNovice, nibblesSetPro, nibblesSetTriton, nibblesToggleGrid, nibblesToggleSurround, nibblesToggleWrap,
    pbNibbles,
};
use crate::ft2_palette::{
    configPalBDown, configPalBUp, configPalContDown, configPalContUp, configPalGDown, configPalGUp, configPalRDown,
    configPalRUp, rbConfigPalArctic, rbConfigPalAuroraBorealis, rbConfigPalBlockMark, rbConfigPalBlues,
    rbConfigPalButttons, rbConfigPalDarkMode, rbConfigPalDesktop, rbConfigPalGold, rbConfigPalHeavyMetal,
    rbConfigPalJungle, rbConfigPalLitheDark, rbConfigPalMouse, rbConfigPalPatternText, rbConfigPalRose,
    rbConfigPalTextOnBlock, rbConfigPalUserDefined, rbConfigPalViolent, rbConfigPalWhyColors, sbPalBPos,
    sbPalContrastPos, sbPalGPos, sbPalRPos,
};
use crate::ft2_pattern_ed::{
    exitPatternEditorExtended, expandPattern, patternEditorExtended, pbAddChan, pbBPMDown, pbBPMUp, pbDecAdd,
    pbEditPattDown, pbEditPattUp, pbIncAdd, pbPattLenDown, pbPattLenUp, pbPosEdDel, pbPosEdIns, pbPosEdLenDown,
    pbPosEdLenUp, pbPosEdPattDown, pbPosEdPattUp, pbPosEdPosDown, pbPosEdPosUp, pbPosEdRepSDown, pbPosEdRepSUp,
    pbSetInstrBank1, pbSetInstrBank10, pbSetInstrBank11, pbSetInstrBank12, pbSetInstrBank13, pbSetInstrBank14,
    pbSetInstrBank15, pbSetInstrBank16, pbSetInstrBank2, pbSetInstrBank3, pbSetInstrBank4, pbSetInstrBank5,
    pbSetInstrBank6, pbSetInstrBank7, pbSetInstrBank8, pbSetInstrBank9, pbSpeedDown, pbSpeedUp, pbSubChan,
    pbSwapInstrBank, pbToggleBadge, pbToggleLogo, pbZap, sampleListScrollDown, sampleListScrollUp, sbPosEdPos,
    sbSmpBankPos, scrollChannelLeft, scrollChannelRight, setChannelScrollPos, shrinkPattern, toggleAdvEdit,
    toggleTranspose,
};
#[cfg(windows)]
use crate::ft2_diskop::{
    pbDiskOpDrive1, pbDiskOpDrive2, pbDiskOpDrive3, pbDiskOpDrive4, pbDiskOpDrive5, pbDiskOpDrive6, pbDiskOpDrive7,
    pbDiskOpDrive8,
};
use crate::ft2_replayer::{pbPlayPtn, pbPlaySong, pbRecPtn, pbRecSng, stopPlaying};
use crate::ft2_sample_ed::{
    clearCopyBuffer, clearSample, copySmp, exitSampleEditor, fixDC, rangeAll, rbSample16bit, rbSample8bit,
    rbSampleForwardLoop, rbSampleNoLoop, rbSamplePingpongLoop, sampCopy, sampCrop, sampCut, sampleBackwards,
    sampleByteSwap, sampleChangeSign, sampMinimize, sampPaste, sampPlayDisplay, sampPlayNoteDown, sampPlayNoteUp,
    sampPlayRange, sampPlayWave, sampRepeatDown, sampRepeatUp, sampReplenDown, sampReplenUp, sampXFade, saveRange,
    scrollSampleData, scrollSampleDataLeft, scrollSampleDataRight, showAll, showRange, smpEdStop, toggleSampleEditor,
    toggleSampleEditorExt, xchgSmp, zoomOut,
};
use crate::ft2_sample_ed_features::{pbSampleEcho, pbSampleMix, pbSampleResample, pbSampleVolume};
use crate::ft2_sampling::startSampling;
use crate::ft2_smpfx::{
    cbSfxNormalization, hideSampleEffectsScreen, pbEffects, pbSfxAddBass, pbSfxAddTreble, pbSfxCyclesDown,
    pbSfxCyclesUp, pbSfxHighPass, pbSfxLowPass, pbSfxResoDown, pbSfxResoUp, pbSfxSaw, pbSfxSetAmp, pbSfxSine,
    pbSfxSquare, pbSfxSubBass, pbSfxSubTreble, pbSfxTriangle, pbSfxUndo,
};
use crate::ft2_trim::{
    cbTrimSmpsTo8Bit, cbTrimUnusedChans, cbTrimUnusedInst, cbTrimUnusedPatt, cbTrimUnusedSamp, cbTrimUnusedSmpData,
    pbTrimCalc, pbTrimDoTrim, toggleTrimScreen,
};
use crate::ft2_wav_renderer::{
    cbToggleWavRenderIndividualTracks, pbWavAmpDown, pbWavAmpUp, pbWavExit, pbWavFreqDown, pbWavFreqUp, pbWavRender,
    pbWavSongEndDown, pbWavSongEndUp, pbWavSongStartDown, pbWavSongStartUp, rbWavRenderBitDepth16,
    rbWavRenderBitDepth32,
};

// radio button groups and scroll bar types (ft2_radiobuttons.h, ft2_scrollbars.h)

const RB_GROUP_CONFIG_AUDIO_BIT_DEPTH: u16 = 110;
const RB_GROUP_CONFIG_AUDIO_FREQ: u16 = 112;
const RB_GROUP_CONFIG_AUDIO_INPUT_FREQ: u16 = 113;
const RB_GROUP_CONFIG_AUDIO_INTERPOLATION: u16 = 111;
const RB_GROUP_CONFIG_FILESORT: u16 = 122;
const RB_GROUP_CONFIG_FONT: u16 = 119;
const RB_GROUP_CONFIG_FREQ_SLIDES: u16 = 114;
const RB_GROUP_CONFIG_MOUSE: u16 = 115;
const RB_GROUP_CONFIG_MOUSE_BUSY: u16 = 116;
const RB_GROUP_CONFIG_PAL_ENTRIES: u16 = 120;
const RB_GROUP_CONFIG_PAL_PRESET: u16 = 121;
const RB_GROUP_CONFIG_PATTERN_CHANS: u16 = 118;
const RB_GROUP_CONFIG_SCOPE: u16 = 117;
const RB_GROUP_CONFIG_SELECT: u16 = 108;
const RB_GROUP_CONFIG_SOUND_BUFF_SIZE: u16 = 109;
const RB_GROUP_CONFIG_WIN_SIZE: u16 = 123;
const RB_GROUP_DISKOP_INS_SAVEAS: u16 = 126;
const RB_GROUP_DISKOP_ITEM: u16 = 124;
const RB_GROUP_DISKOP_MOD_SAVEAS: u16 = 125;
const RB_GROUP_DISKOP_PAT_SAVEAS: u16 = 128;
const RB_GROUP_DISKOP_SMP_SAVEAS: u16 = 127;
const RB_GROUP_DISKOP_TRK_SAVEAS: u16 = 129;
const RB_GROUP_HELP: u16 = 102;
const RB_GROUP_INST_WAVEFORM: u16 = 107;
const RB_GROUP_NIBBLES_DIFFICULTY: u16 = 104;
const RB_GROUP_NIBBLES_PLAYERS: u16 = 103;
const RB_GROUP_SAMPLE_DEPTH: u16 = 106;
const RB_GROUP_SAMPLE_LOOP: u16 = 105;
const RB_GROUP_WAV_RENDER_BITDEPTH: u16 = 130;
const SCROLLBAR_DYNAMIC_THUMB_SIZE: u8 = 1;
const SCROLLBAR_FIXED_THUMB_SIZE: u8 = 0;
const SCROLLBAR_HORIZONTAL: u8 = 0;
const SCROLLBAR_VERTICAL: u8 = 1;

/// `PATH_MAX` (the Disk Op file name box's length: per platform)
const PATH_MAX: u16 = crate::ft2_diskop::PATH_MAX as u16;

// the callbacks

/// A caption.
const fn s(t: &'static CStr) -> *mut c_char {
    t.as_ptr() as *mut c_char
}

const fn checkbox(x: u16, y: u16, clickAreaWidth: u16, clickAreaHeight: u16, callbackFunc: Option<unsafe fn()>) -> CheckBox {
    let mut e: CheckBox = unsafe { std::mem::zeroed() };
    e.x = x;
    e.y = y;
    e.clickAreaWidth = clickAreaWidth;
    e.clickAreaHeight = clickAreaHeight;
    e.callbackFunc = callbackFunc;
    e
}

/// The checkBoxes table as defined (the static below starts as this).
pub(crate) const fn checkBoxes_table() -> [CheckBox; NUM_CHECKBOXES] {
    let mut t: [CheckBox; NUM_CHECKBOXES] = unsafe { std::mem::zeroed() };
    t[1] = checkbox(3, 133, 70, 12, Some(nibblesToggleSurround));
    t[2] = checkbox(3, 146, 40, 12, Some(nibblesToggleGrid));
    t[3] = checkbox(3, 159, 45, 12, Some(nibblesToggleWrap));
    t[4] = checkbox(113, 94, 105, 12, Some(toggleCopyMaskEnable));
    t[5] = checkbox(237, 107, 13, 12, Some(toggleCopyMask0));
    t[6] = checkbox(237, 120, 13, 12, Some(toggleCopyMask1));
    t[7] = checkbox(237, 133, 13, 12, Some(toggleCopyMask2));
    t[8] = checkbox(237, 146, 13, 12, Some(toggleCopyMask3));
    t[9] = checkbox(237, 159, 13, 12, Some(toggleCopyMask4));
    t[10] = checkbox(256, 107, 13, 12, Some(togglePasteMask0));
    t[11] = checkbox(256, 120, 13, 12, Some(togglePasteMask1));
    t[12] = checkbox(256, 133, 13, 12, Some(togglePasteMask2));
    t[13] = checkbox(256, 146, 13, 12, Some(togglePasteMask3));
    t[14] = checkbox(256, 159, 13, 12, Some(togglePasteMask4));
    t[15] = checkbox(275, 107, 13, 12, Some(toggleTranspMask0));
    t[16] = checkbox(275, 120, 13, 12, Some(toggleTranspMask1));
    t[17] = checkbox(275, 133, 13, 12, Some(toggleTranspMask2));
    t[18] = checkbox(275, 146, 13, 12, Some(toggleTranspMask3));
    t[19] = checkbox(275, 159, 13, 12, Some(toggleTranspMask4));
    t[20] = checkbox(3, 175, 118, 12, Some(cbVEnv));
    t[21] = checkbox(341, 192, 64, 12, Some(cbVEnvSus));
    t[22] = checkbox(341, 217, 70, 12, Some(cbVEnvLoop));
    t[23] = checkbox(3, 262, 123, 12, Some(cbPEnv));
    t[24] = checkbox(341, 279, 64, 12, Some(cbPEnvSus));
    t[25] = checkbox(341, 304, 70, 12, Some(cbPEnvLoop));
    t[26] = checkbox(3, 112, 148, 12, Some(cbInstMidiEnable));
    t[27] = checkbox(172, 112, 103, 12, Some(cbInstMuteComputer));
    t[28] = checkbox(119, 384, 95, 12, Some(cbSfxNormalization));
    t[29] = checkbox(3, 107, 113, 12, Some(cbTrimUnusedPatt));
    t[30] = checkbox(3, 120, 132, 12, Some(cbTrimUnusedInst));
    t[31] = checkbox(3, 133, 110, 12, Some(cbTrimUnusedSamp));
    t[32] = checkbox(3, 146, 115, 12, Some(cbTrimUnusedChans));
    t[33] = checkbox(3, 159, 130, 12, Some(cbTrimUnusedSmpData));
    t[34] = checkbox(139, 94, 149, 12, Some(cbTrimSmpsTo8Bit));
    t[35] = checkbox(3, 91, 77, 12, Some(cbToggleAutoSaveConfig));
    t[36] = checkbox(389, 158, 121, 12, Some(cbMorePreciseBPM));
    t[37] = checkbox(522, 158, 106, 12, Some(cbConfigVolRamp));
    t[38] = checkbox(113, 14, 108, 12, Some(cbConfigPattStretch));
    t[39] = checkbox(113, 27, 117, 12, Some(cbConfigHexCount));
    t[40] = checkbox(113, 40, 81, 12, Some(cbConfigAccidential));
    t[41] = checkbox(113, 53, 92, 12, Some(cbConfigShowZeroes));
    t[42] = checkbox(113, 66, 81, 12, Some(cbConfigFramework));
    t[43] = checkbox(113, 79, 128, 12, Some(cbConfigLineColors));
    t[44] = checkbox(113, 92, 126, 12, Some(cbConfigChanNums));
    t[45] = checkbox(255, 14, 136, 12, Some(cbConfigShowVolCol));
    t[46] = checkbox(237, 108, 13, 12, Some(cbEnableCustomPointer));
    t[47] = checkbox(255, 158, 111, 12, Some(cbSoftwareMouse));
    t[48] = checkbox(212, 2, 150, 12, Some(cbSampCutToBuff));
    t[49] = checkbox(212, 15, 153, 12, Some(cbPattCutToBuff));
    t[50] = checkbox(212, 28, 159, 12, Some(cbKillNotesAtStop));
    t[51] = checkbox(212, 41, 149, 12, Some(cbFileOverwriteWarn));
    t[52] = checkbox(212, 68, 130, 12, Some(cbMultiChanRec));
    t[53] = checkbox(212, 81, 157, 12, Some(cbMultiChanKeyJazz));
    t[54] = checkbox(212, 94, 114, 12, Some(cbMultiChanEdit));
    t[55] = checkbox(212, 107, 143, 12, Some(cbRecKeyOff));
    t[56] = checkbox(212, 120, 89, 12, Some(cbQuantization));
    t[57] = checkbox(212, 133, 180, 24, Some(cbChangePattLenInsDel));
    t[58] = checkbox(212, 159, 174, 12, Some(cbAltPatternLayout));
    t[59] = checkbox(411, 93, 83, 12, Some(cbMIDIEnable));
    t[60] = checkbox(530, 106, 29, 12, Some(cbMIDIRecAllChn));
    t[61] = checkbox(411, 119, 121, 12, Some(cbMIDIRecTransp));
    t[62] = checkbox(411, 132, 109, 12, Some(cbMIDIRecVelocity));
    t[63] = checkbox(411, 145, 124, 12, Some(cbMIDIRecAftert));
    t[64] = checkbox(113, 115, 75, 12, Some(cbVsyncOff));
    t[65] = checkbox(113, 128, 78, 12, Some(cbFullScreen));
    t[66] = checkbox(113, 141, 75, 12, Some(cbStretchImage));
    t[67] = checkbox(113, 154, 78, 12, Some(cbPixelFilter));
    t[68] = checkbox(70, 106, 58, 12, Some(cbDiskOpAllFiles));
    t[69] = checkbox(62, 157, 159, 12, Some(cbToggleWavRenderIndividualTracks));
    t
}

pub static mut checkBoxes: [CheckBox; NUM_CHECKBOXES] = checkBoxes_table();

const fn radiobutton(x: u16, y: u16, clickAreaWidth: u16, group: u16, callbackFunc: Option<unsafe fn()>) -> RadioButton {
    let mut e: RadioButton = unsafe { std::mem::zeroed() };
    e.x = x;
    e.y = y;
    e.clickAreaWidth = clickAreaWidth;
    e.group = group;
    e.callbackFunc = callbackFunc;
    e
}

/// The radioButtons table as defined (the static below starts as this).
pub(crate) const fn radioButtons_table() -> [RadioButton; NUM_RADIOBUTTONS] {
    let mut t: [RadioButton; NUM_RADIOBUTTONS] = unsafe { std::mem::zeroed() };
    t[0] = radiobutton(5, 18, 69, RB_GROUP_HELP, Some(rbHelpFeatures));
    t[1] = radiobutton(5, 34, 60, RB_GROUP_HELP, Some(rbHelpEffects));
    t[2] = radiobutton(5, 50, 86, RB_GROUP_HELP, Some(rbHelpKeybindings));
    t[3] = radiobutton(5, 66, 109, RB_GROUP_HELP, Some(rbHelpHowToUseFT2));
    t[4] = radiobutton(5, 82, 101, RB_GROUP_HELP, Some(rbHelpFAQ));
    t[5] = radiobutton(5, 98, 86, RB_GROUP_HELP, Some(rbHelpKnownBugs));
    t[6] = radiobutton(4, 105, 61, RB_GROUP_NIBBLES_PLAYERS, Some(nibblesSet1Player));
    t[7] = radiobutton(4, 119, 68, RB_GROUP_NIBBLES_PLAYERS, Some(nibblesSet2Players));
    t[8] = radiobutton(79, 117, 55, RB_GROUP_NIBBLES_DIFFICULTY, Some(nibblesSetNovice));
    t[9] = radiobutton(79, 131, 63, RB_GROUP_NIBBLES_DIFFICULTY, Some(nibblesSetAverage));
    t[10] = radiobutton(79, 145, 34, RB_GROUP_NIBBLES_DIFFICULTY, Some(nibblesSetPro));
    t[11] = radiobutton(79, 159, 50, RB_GROUP_NIBBLES_DIFFICULTY, Some(nibblesSetTriton));
    t[12] = radiobutton(357, 351, 58, RB_GROUP_SAMPLE_LOOP, Some(rbSampleNoLoop));
    t[13] = radiobutton(357, 368, 62, RB_GROUP_SAMPLE_LOOP, Some(rbSampleForwardLoop));
    t[14] = radiobutton(357, 385, 67, RB_GROUP_SAMPLE_LOOP, Some(rbSamplePingpongLoop));
    t[15] = radiobutton(431, 368, 44, RB_GROUP_SAMPLE_DEPTH, Some(rbSample8bit));
    t[16] = radiobutton(431, 383, 50, RB_GROUP_SAMPLE_DEPTH, Some(rbSample16bit));
    t[17] = radiobutton(442, 279, 25, RB_GROUP_INST_WAVEFORM, Some(rbVibWaveSine));
    t[18] = radiobutton(472, 279, 25, RB_GROUP_INST_WAVEFORM, Some(rbVibWaveSquare));
    t[19] = radiobutton(502, 279, 25, RB_GROUP_INST_WAVEFORM, Some(rbVibWaveRampDown));
    t[20] = radiobutton(532, 279, 25, RB_GROUP_INST_WAVEFORM, Some(rbVibWaveRampUp));
    t[21] = radiobutton(5, 18, 48, RB_GROUP_CONFIG_SELECT, Some(rbConfigAudio));
    t[22] = radiobutton(5, 34, 57, RB_GROUP_CONFIG_SELECT, Some(rbConfigLayout));
    t[23] = radiobutton(5, 50, 97, RB_GROUP_CONFIG_SELECT, Some(rbConfigMiscellaneous));
    t[24] = radiobutton(5, 66, 72, RB_GROUP_CONFIG_SELECT, Some(rbConfigMidiInput));
    t[25] = radiobutton(390, 2, 104, RB_GROUP_CONFIG_SOUND_BUFF_SIZE, Some(rbConfigAudioShorterLatency));
    t[26] = radiobutton(390, 16, 104, RB_GROUP_CONFIG_SOUND_BUFF_SIZE, Some(rbConfigAudioMediumLatency));
    t[27] = radiobutton(390, 30, 99, RB_GROUP_CONFIG_SOUND_BUFF_SIZE, Some(rbConfigAudioBiggerLatency));
    t[28] = radiobutton(390, 59, 51, RB_GROUP_CONFIG_AUDIO_BIT_DEPTH, Some(rbConfigAudio16Bit));
    t[29] = radiobutton(453, 59, 51, RB_GROUP_CONFIG_AUDIO_BIT_DEPTH, Some(rbConfigAudio32BitFloat));
    t[30] = radiobutton(390, 75, 109, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, Some(rbConfigAudioIntrpDisabled));
    t[31] = radiobutton(390, 89, 91, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, Some(rbConfigAudioIntrpLinear));
    t[32] = radiobutton(390, 103, 110, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, Some(rbConfigAudioIntrpQuadratic));
    t[33] = radiobutton(390, 117, 86, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, Some(rbConfigAudioIntrpCubic));
    t[34] = radiobutton(390, 131, 95, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, Some(rbConfigAudioIntrpSinc8));
    t[35] = radiobutton(390, 145, 102, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, Some(rbConfigAudioIntrpSinc16));
    t[36] = radiobutton(523, 16, 65, RB_GROUP_CONFIG_AUDIO_FREQ, Some(rbConfigAudio44kHz));
    t[37] = radiobutton(523, 30, 65, RB_GROUP_CONFIG_AUDIO_FREQ, Some(rbConfigAudio48kHz));
    t[38] = radiobutton(523, 44, 65, RB_GROUP_CONFIG_AUDIO_FREQ, Some(rbConfigAudio96kHz));
    t[39] = radiobutton(180, 156, 60, RB_GROUP_CONFIG_AUDIO_INPUT_FREQ, Some(rbConfigAudioInput44kHz));
    t[40] = radiobutton(251, 156, 60, RB_GROUP_CONFIG_AUDIO_INPUT_FREQ, Some(rbConfigAudioInput48kHz));
    t[41] = radiobutton(322, 156, 60, RB_GROUP_CONFIG_AUDIO_INPUT_FREQ, Some(rbConfigAudioInput96kHz));
    t[42] = radiobutton(523, 74, 49, RB_GROUP_CONFIG_FREQ_SLIDES, Some(rbConfigFreqSlidesAmiga));
    t[43] = radiobutton(523, 88, 107, RB_GROUP_CONFIG_FREQ_SLIDES, Some(rbConfigFreqSlidesLinear));
    t[44] = radiobutton(115, 120, 41, RB_GROUP_CONFIG_MOUSE, Some(rbConfigMouseNice));
    t[45] = radiobutton(178, 120, 41, RB_GROUP_CONFIG_MOUSE, Some(rbConfigMouseUgly));
    t[46] = radiobutton(115, 134, 47, RB_GROUP_CONFIG_MOUSE, Some(rbConfigMouseAwful));
    t[47] = radiobutton(178, 134, 55, RB_GROUP_CONFIG_MOUSE, Some(rbConfigMouseUsable));
    t[48] = radiobutton(115, 159, 51, RB_GROUP_CONFIG_MOUSE_BUSY, Some(rbConfigMouseBusyVogue));
    t[49] = radiobutton(178, 159, 45, RB_GROUP_CONFIG_MOUSE_BUSY, Some(rbConfigMouseBusyMrH));
    t[50] = radiobutton(305, 145, 38, RB_GROUP_CONFIG_SCOPE, Some(rbConfigScopeStandard));
    t[51] = radiobutton(346, 145, 46, RB_GROUP_CONFIG_SCOPE, Some(rbConfigScopeLined));
    t[52] = radiobutton(257, 42, 78, RB_GROUP_CONFIG_PATTERN_CHANS, Some(rbConfigPatt4Chans));
    t[53] = radiobutton(257, 56, 78, RB_GROUP_CONFIG_PATTERN_CHANS, Some(rbConfigPatt6Chans));
    t[54] = radiobutton(257, 70, 78, RB_GROUP_CONFIG_PATTERN_CHANS, Some(rbConfigPatt8Chans));
    t[55] = radiobutton(257, 84, 85, RB_GROUP_CONFIG_PATTERN_CHANS, Some(rbConfigPatt12Chans));
    t[56] = radiobutton(257, 114, 62, RB_GROUP_CONFIG_FONT, Some(rbConfigFontCapitals));
    t[57] = radiobutton(323, 114, 68, RB_GROUP_CONFIG_FONT, Some(rbConfigFontLowerCase));
    t[58] = radiobutton(257, 129, 54, RB_GROUP_CONFIG_FONT, Some(rbConfigFontFuture));
    t[59] = radiobutton(323, 129, 40, RB_GROUP_CONFIG_FONT, Some(rbConfigFontBold));
    t[60] = radiobutton(399, 2, 88, RB_GROUP_CONFIG_PAL_ENTRIES, Some(rbConfigPalPatternText));
    t[61] = radiobutton(399, 16, 79, RB_GROUP_CONFIG_PAL_ENTRIES, Some(rbConfigPalBlockMark));
    t[62] = radiobutton(399, 30, 97, RB_GROUP_CONFIG_PAL_ENTRIES, Some(rbConfigPalTextOnBlock));
    t[63] = radiobutton(399, 44, 52, RB_GROUP_CONFIG_PAL_ENTRIES, Some(rbConfigPalMouse));
    t[64] = radiobutton(399, 58, 63, RB_GROUP_CONFIG_PAL_ENTRIES, Some(rbConfigPalDesktop));
    t[65] = radiobutton(399, 72, 61, RB_GROUP_CONFIG_PAL_ENTRIES, Some(rbConfigPalButttons));
    t[66] = radiobutton(399, 89, 50, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalArctic));
    t[67] = radiobutton(512, 89, 81, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalLitheDark));
    t[68] = radiobutton(399, 103, 105, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalAuroraBorealis));
    t[69] = radiobutton(512, 103, 45, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalRose));
    t[70] = radiobutton(399, 117, 47, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalBlues));
    t[71] = radiobutton(512, 117, 77, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalDarkMode));
    t[72] = radiobutton(399, 131, 40, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalGold));
    t[73] = radiobutton(512, 131, 56, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalViolent));
    t[74] = radiobutton(399, 145, 87, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalHeavyMetal));
    t[75] = radiobutton(512, 145, 87, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalWhyColors));
    t[76] = radiobutton(399, 159, 54, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalJungle));
    t[77] = radiobutton(512, 159, 90, RB_GROUP_CONFIG_PAL_PRESET, Some(rbConfigPalUserDefined));
    t[78] = radiobutton(114, 15, 75, RB_GROUP_CONFIG_FILESORT, Some(rbFileSortExt));
    t[79] = radiobutton(114, 29, 67, RB_GROUP_CONFIG_FILESORT, Some(rbFileSortName));
    t[80] = radiobutton(114, 58, 60, RB_GROUP_CONFIG_WIN_SIZE, Some(rbWinSizeAuto));
    t[81] = radiobutton(114, 72, 31, RB_GROUP_CONFIG_WIN_SIZE, Some(rbWinSize1x));
    t[82] = radiobutton(156, 72, 31, RB_GROUP_CONFIG_WIN_SIZE, Some(rbWinSize3x));
    t[83] = radiobutton(114, 86, 31, RB_GROUP_CONFIG_WIN_SIZE, Some(rbWinSize2x));
    t[84] = radiobutton(156, 86, 31, RB_GROUP_CONFIG_WIN_SIZE, Some(rbWinSize4x));
    t[85] = radiobutton(4, 16, 55, RB_GROUP_DISKOP_ITEM, Some(rbDiskOpModule));
    t[86] = radiobutton(4, 30, 45, RB_GROUP_DISKOP_ITEM, Some(rbDiskOpInstr));
    t[87] = radiobutton(4, 44, 56, RB_GROUP_DISKOP_ITEM, Some(rbDiskOpSample));
    t[88] = radiobutton(4, 58, 59, RB_GROUP_DISKOP_ITEM, Some(rbDiskOpPattern));
    t[89] = radiobutton(4, 72, 50, RB_GROUP_DISKOP_ITEM, Some(rbDiskOpTrack));
    t[90] = radiobutton(4, 100, 40, RB_GROUP_DISKOP_MOD_SAVEAS, Some(rbDiskOpModSaveMod));
    t[91] = radiobutton(4, 114, 33, RB_GROUP_DISKOP_MOD_SAVEAS, Some(rbDiskOpModSaveXm));
    t[92] = radiobutton(4, 128, 40, RB_GROUP_DISKOP_MOD_SAVEAS, Some(rbDiskOpModSaveWav));
    t[93] = radiobutton(4, 100, 29, RB_GROUP_DISKOP_INS_SAVEAS, None);
    t[94] = radiobutton(4, 100, 40, RB_GROUP_DISKOP_SMP_SAVEAS, Some(rbDiskOpSmpSaveRaw));
    t[95] = radiobutton(4, 114, 34, RB_GROUP_DISKOP_SMP_SAVEAS, Some(rbDiskOpSmpSaveIff));
    t[96] = radiobutton(4, 128, 40, RB_GROUP_DISKOP_SMP_SAVEAS, Some(rbDiskOpSmpSaveWav));
    t[97] = radiobutton(4, 100, 33, RB_GROUP_DISKOP_PAT_SAVEAS, None);
    t[98] = radiobutton(4, 100, 31, RB_GROUP_DISKOP_TRK_SAVEAS, None);
    t[99] = radiobutton(130, 95, 52, RB_GROUP_WAV_RENDER_BITDEPTH, Some(rbWavRenderBitDepth16));
    t[100] = radiobutton(195, 95, 93, RB_GROUP_WAV_RENDER_BITDEPTH, Some(rbWavRenderBitDepth32));
    t
}

pub static mut radioButtons: [RadioButton; NUM_RADIOBUTTONS] = radioButtons_table();

const fn pushbutton(x: u16, y: u16, w: u16, h: u16, preDelay: u8, delayFrames: u8, caption: *mut c_char, caption2: *mut c_char, callbackFuncOnDown: Option<unsafe fn()>, callbackFuncOnUp: Option<unsafe fn()>) -> PushButton {
    let mut e: PushButton = unsafe { std::mem::zeroed() };
    e.x = x;
    e.y = y;
    e.w = w;
    e.h = h;
    e.preDelay = preDelay;
    e.delayFrames = delayFrames;
    e.caption = caption;
    e.caption2 = caption2;
    e.callbackFuncOnDown = callbackFuncOnDown;
    e.callbackFuncOnUp = callbackFuncOnUp;
    e
}

/// The pushButtons table as defined (the static below starts as this).
pub(crate) const fn pushButtons_table() -> [PushButton; NUM_PUSHBUTTONS] {
    // (the push buttons after the Windows drive buttons)
    const D: usize = PB_DRIVE_SHIFT as usize;
    let mut t: [PushButton; NUM_PUSHBUTTONS] = unsafe { std::mem::zeroed() };
    t[8] = pushbutton(55, 2, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbPosEdPosDown), None);
    t[9] = pushbutton(55, 36, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbPosEdPosUp), None);
    t[10] = pushbutton(74, 2, 35, 16, 1, 6, s(c"Ins."), null_mut(), Some(pbPosEdIns), None);
    t[11] = pushbutton(74, 19, 18, 13, 1, 6, s(c"\x01"), null_mut(), Some(pbPosEdPattUp), None);
    t[12] = pushbutton(91, 19, 18, 13, 1, 6, s(c"\x02"), null_mut(), Some(pbPosEdPattDown), None);
    t[13] = pushbutton(74, 33, 35, 16, 1, 6, s(c"Del."), null_mut(), Some(pbPosEdDel), None);
    t[14] = pushbutton(74, 50, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbPosEdLenUp), None);
    t[15] = pushbutton(91, 50, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbPosEdLenDown), None);
    t[16] = pushbutton(74, 62, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbPosEdRepSUp), None);
    t[17] = pushbutton(91, 62, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbPosEdRepSDown), None);
    t[18] = pushbutton(168, 34, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbBPMUp), None);
    t[19] = pushbutton(185, 34, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbBPMDown), None);
    t[20] = pushbutton(168, 48, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbSpeedUp), None);
    t[21] = pushbutton(185, 48, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbSpeedDown), None);
    t[22] = pushbutton(168, 62, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbIncAdd), None);
    t[23] = pushbutton(185, 62, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbDecAdd), None);
    t[24] = pushbutton(253, 34, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbEditPattUp), None);
    t[25] = pushbutton(270, 34, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbEditPattDown), None);
    t[26] = pushbutton(253, 48, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbPattLenUp), None);
    t[27] = pushbutton(270, 48, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbPattLenDown), None);
    t[28] = pushbutton(209, 62, 40, 13, 0, 0, s(c"Expd."), null_mut(), None, Some(expandPattern));
    t[29] = pushbutton(248, 62, 40, 13, 0, 0, s(c"Srnk."), null_mut(), None, Some(shrinkPattern));
    t[30] = pushbutton(112, 0, 154, 32, 0, 0, null_mut(), null_mut(), None, Some(pbToggleLogo));
    t[31] = pushbutton(266, 0, 25, 32, 0, 0, null_mut(), null_mut(), None, Some(pbToggleBadge));
    t[32] = pushbutton(294, 2, 59, 16, 0, 0, s(c"About"), null_mut(), None, Some(showAboutScreen));
    t[33] = pushbutton(294, 19, 59, 16, 0, 0, s(c"Nibbles"), null_mut(), None, Some(pbNibbles));
    t[34] = pushbutton(294, 36, 59, 16, 0, 0, s(c"Zap"), null_mut(), None, Some(pbZap));
    t[35] = pushbutton(294, 53, 59, 16, 0, 0, s(c"Trim"), null_mut(), None, Some(toggleTrimScreen));
    t[36] = pushbutton(294, 70, 59, 16, 0, 0, s(c"Extend"), null_mut(), None, Some(patternEditorExtended));
    t[37] = pushbutton(294, 87, 59, 16, 0, 0, s(c"Transps."), null_mut(), None, Some(toggleTranspose));
    t[38] = pushbutton(294, 104, 59, 16, 0, 0, s(c"I.E.Ext."), null_mut(), None, Some(toggleInstEditorExt));
    t[39] = pushbutton(294, 121, 59, 16, 0, 0, s(c"S.E.Ext."), null_mut(), None, Some(toggleSampleEditorExt));
    t[40] = pushbutton(294, 138, 59, 16, 0, 0, s(c"Adv. Edit"), null_mut(), None, Some(toggleAdvEdit));
    t[41] = pushbutton(294, 155, 30, 16, 0, 0, s(c"Add"), null_mut(), None, Some(pbAddChan));
    t[42] = pushbutton(323, 155, 30, 16, 0, 0, s(c"Sub"), null_mut(), None, Some(pbSubChan));
    t[43] = pushbutton(359, 2, 59, 16, 0, 0, s(c"Play sng."), null_mut(), None, Some(pbPlaySong));
    t[44] = pushbutton(359, 19, 59, 16, 0, 0, s(c"Play ptn."), null_mut(), None, Some(pbPlayPtn));
    t[45] = pushbutton(359, 36, 59, 16, 0, 0, s(c"Stop"), null_mut(), None, Some(stopPlaying));
    t[46] = pushbutton(359, 53, 59, 16, 0, 0, s(c"Rec. sng."), null_mut(), None, Some(pbRecSng));
    t[47] = pushbutton(359, 70, 59, 16, 0, 0, s(c"Rec. ptn."), null_mut(), None, Some(pbRecPtn));
    t[48] = pushbutton(359, 87, 59, 16, 0, 0, s(c"Disk op."), null_mut(), None, Some(toggleDiskOpScreen));
    t[49] = pushbutton(359, 104, 59, 16, 0, 0, s(c"Instr. Ed."), null_mut(), None, Some(toggleInstEditor));
    t[50] = pushbutton(359, 121, 59, 16, 0, 0, s(c"Smp. Ed."), null_mut(), None, Some(toggleSampleEditor));
    t[51] = pushbutton(359, 138, 59, 16, 0, 0, s(c"Config"), null_mut(), None, Some(showConfigScreen));
    t[52] = pushbutton(359, 155, 59, 16, 0, 0, s(c"Help"), null_mut(), None, Some(showHelpScreen));
    t[53] = pushbutton(115, 35, 46, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(exitPatternEditorExtended));
    t[54] = pushbutton(590, 2, 39, 16, 0, 0, s(c"01-08"), null_mut(), None, Some(pbSetInstrBank1));
    t[55] = pushbutton(590, 19, 39, 16, 0, 0, s(c"09-10"), null_mut(), None, Some(pbSetInstrBank2));
    t[56] = pushbutton(590, 36, 39, 16, 0, 0, s(c"11-18"), null_mut(), None, Some(pbSetInstrBank3));
    t[57] = pushbutton(590, 53, 39, 16, 0, 0, s(c"19-20"), null_mut(), None, Some(pbSetInstrBank4));
    t[58] = pushbutton(590, 73, 39, 16, 0, 0, s(c"21-28"), null_mut(), None, Some(pbSetInstrBank5));
    t[59] = pushbutton(590, 90, 39, 16, 0, 0, s(c"29-30"), null_mut(), None, Some(pbSetInstrBank6));
    t[60] = pushbutton(590, 107, 39, 16, 0, 0, s(c"31-38"), null_mut(), None, Some(pbSetInstrBank7));
    t[61] = pushbutton(590, 124, 39, 16, 0, 0, s(c"39-40"), null_mut(), None, Some(pbSetInstrBank8));
    t[62] = pushbutton(590, 2, 39, 16, 0, 0, s(c"41-48"), null_mut(), None, Some(pbSetInstrBank9));
    t[63] = pushbutton(590, 19, 39, 16, 0, 0, s(c"49-50"), null_mut(), None, Some(pbSetInstrBank10));
    t[64] = pushbutton(590, 36, 39, 16, 0, 0, s(c"51-58"), null_mut(), None, Some(pbSetInstrBank11));
    t[65] = pushbutton(590, 53, 39, 16, 0, 0, s(c"59-60"), null_mut(), None, Some(pbSetInstrBank12));
    t[66] = pushbutton(590, 73, 39, 16, 0, 0, s(c"61-68"), null_mut(), None, Some(pbSetInstrBank13));
    t[67] = pushbutton(590, 90, 39, 16, 0, 0, s(c"69-70"), null_mut(), None, Some(pbSetInstrBank14));
    t[68] = pushbutton(590, 107, 39, 16, 0, 0, s(c"71-78"), null_mut(), None, Some(pbSetInstrBank15));
    t[69] = pushbutton(590, 124, 39, 16, 0, 0, s(c"79-80"), null_mut(), None, Some(pbSetInstrBank16));
    t[70] = pushbutton(590, 144, 39, 27, 0, 0, s(c"Swap"), s(c"Bank"), None, Some(pbSwapInstrBank));
    t[71] = pushbutton(566, 99, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(sampleListScrollUp), None);
    t[72] = pushbutton(566, 140, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(sampleListScrollDown), None);
    t[73] = pushbutton(568, 104, 61, 16, 0, 0, s(c"Play"), null_mut(), None, Some(nibblesPlay));
    t[74] = pushbutton(568, 121, 61, 16, 0, 0, s(c"Help"), null_mut(), None, Some(nibblesHelp));
    t[75] = pushbutton(568, 138, 61, 16, 0, 0, s(c"Highs"), null_mut(), None, Some(nibblesHighScore));
    t[76] = pushbutton(568, 155, 61, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(nibblesExit));
    t[77] = pushbutton(3, 138, 51, 16, 0, 0, s(c"Track"), null_mut(), None, Some(remapTrack));
    t[78] = pushbutton(55, 138, 52, 16, 0, 0, s(c"Pattern"), null_mut(), None, Some(remapPattern));
    t[79] = pushbutton(3, 155, 51, 16, 0, 0, s(c"Song"), null_mut(), None, Some(remapSong));
    t[80] = pushbutton(55, 155, 52, 16, 0, 0, s(c"Block"), null_mut(), None, Some(remapBlock));
    t[81] = pushbutton(4, 153, 59, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(exitAboutScreen));
    t[82] = pushbutton(3, 155, 59, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(exitHelpScreen));
    t[83] = pushbutton(611, 2, 18, 13, 1, 3, s(c"\x01"), null_mut(), Some(helpScrollUp), None);
    t[84] = pushbutton(611, 158, 18, 13, 1, 3, s(c"\x02"), null_mut(), Some(helpScrollDown), None);
    t[85] = pushbutton(3, 385, 25, 13, 1, 4, s(c"\x03"), null_mut(), Some(scrollChannelLeft), None);
    t[86] = pushbutton(604, 385, 25, 13, 1, 4, s(c"\x04"), null_mut(), Some(scrollChannelRight), None);
    t[87] = pushbutton(56, 110, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(trackTranspCurInsUp));
    t[88] = pushbutton(76, 110, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(trackTranspCurInsDn));
    t[89] = pushbutton(98, 110, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(trackTranspCurIns12Up));
    t[90] = pushbutton(133, 110, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(trackTranspCurIns12Dn));
    t[91] = pushbutton(175, 110, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(trackTranspAllInsUp));
    t[92] = pushbutton(195, 110, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(trackTranspAllInsDn));
    t[93] = pushbutton(217, 110, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(trackTranspAllIns12Up));
    t[94] = pushbutton(252, 110, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(trackTranspAllIns12Dn));
    t[95] = pushbutton(56, 125, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(pattTranspCurInsUp));
    t[96] = pushbutton(76, 125, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(pattTranspCurInsDn));
    t[97] = pushbutton(98, 125, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(pattTranspCurIns12Up));
    t[98] = pushbutton(133, 125, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(pattTranspCurIns12Dn));
    t[99] = pushbutton(175, 125, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(pattTranspAllInsUp));
    t[100] = pushbutton(195, 125, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(pattTranspAllInsDn));
    t[101] = pushbutton(217, 125, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(pattTranspAllIns12Up));
    t[102] = pushbutton(252, 125, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(pattTranspAllIns12Dn));
    t[103] = pushbutton(56, 140, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(songTranspCurInsUp));
    t[104] = pushbutton(76, 140, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(songTranspCurInsDn));
    t[105] = pushbutton(98, 140, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(songTranspCurIns12Up));
    t[106] = pushbutton(133, 140, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(songTranspCurIns12Dn));
    t[107] = pushbutton(175, 140, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(songTranspAllInsUp));
    t[108] = pushbutton(195, 140, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(songTranspAllInsDn));
    t[109] = pushbutton(217, 140, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(songTranspAllIns12Up));
    t[110] = pushbutton(252, 140, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(songTranspAllIns12Dn));
    t[111] = pushbutton(56, 155, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(blockTranspCurInsUp));
    t[112] = pushbutton(76, 155, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(blockTranspCurInsDn));
    t[113] = pushbutton(98, 155, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(blockTranspCurIns12Up));
    t[114] = pushbutton(133, 155, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(blockTranspCurIns12Dn));
    t[115] = pushbutton(175, 155, 21, 16, 0, 0, s(c"up"), null_mut(), None, Some(blockTranspAllInsUp));
    t[116] = pushbutton(195, 155, 21, 16, 0, 0, s(c"dn"), null_mut(), None, Some(blockTranspAllInsDn));
    t[117] = pushbutton(217, 155, 36, 16, 0, 0, s(c"12up"), null_mut(), None, Some(blockTranspAllIns12Up));
    t[118] = pushbutton(252, 155, 36, 16, 0, 0, s(c"12dn"), null_mut(), None, Some(blockTranspAllIns12Dn));
    t[119] = pushbutton(3, 331, 23, 13, 1, 3, s(c"\x03"), null_mut(), Some(scrollSampleDataLeft), None);
    t[120] = pushbutton(606, 331, 23, 13, 1, 3, s(c"\x04"), null_mut(), Some(scrollSampleDataRight), None);
    t[121] = pushbutton(38, 356, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(sampPlayNoteUp), None);
    t[122] = pushbutton(38, 368, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(sampPlayNoteDown), None);
    t[123] = pushbutton(3, 382, 53, 16, 0, 0, s(c"Stop"), null_mut(), None, Some(smpEdStop));
    t[124] = pushbutton(57, 348, 55, 16, 0, 0, s(c"Wave"), null_mut(), None, Some(sampPlayWave));
    t[125] = pushbutton(57, 365, 55, 16, 0, 0, s(c"Range"), null_mut(), None, Some(sampPlayRange));
    t[126] = pushbutton(57, 382, 55, 16, 0, 0, s(c"Display"), null_mut(), None, Some(sampPlayDisplay));
    t[127] = pushbutton(118, 348, 63, 16, 0, 0, s(c"Show r."), null_mut(), None, Some(showRange));
    t[128] = pushbutton(118, 365, 63, 16, 0, 0, s(c"Range all"), null_mut(), None, Some(rangeAll));
    t[129] = pushbutton(118, 382, 63, 16, 0, 0, s(c"Sample"), null_mut(), None, Some(startSampling));
    t[130] = pushbutton(182, 348, 63, 16, 0, 0, s(c"Zoom out"), null_mut(), None, Some(zoomOut));
    t[131] = pushbutton(182, 365, 63, 16, 0, 0, s(c"Show all"), null_mut(), None, Some(showAll));
    t[132] = pushbutton(182, 382, 63, 16, 0, 0, s(c"Save rng."), null_mut(), None, Some(saveRange));
    t[133] = pushbutton(251, 348, 43, 16, 0, 0, s(c"Cut"), null_mut(), None, Some(sampCut));
    t[134] = pushbutton(251, 365, 43, 16, 0, 0, s(c"Copy"), null_mut(), None, Some(sampCopy));
    t[135] = pushbutton(251, 382, 43, 16, 0, 0, s(c"Paste"), null_mut(), None, Some(sampPaste));
    t[136] = pushbutton(300, 348, 50, 16, 0, 0, s(c"Crop"), null_mut(), None, Some(sampCrop));
    t[137] = pushbutton(300, 365, 50, 16, 0, 0, s(c"Volume"), null_mut(), None, Some(pbSampleVolume));
    t[138] = pushbutton(300, 382, 50, 16, 0, 0, s(c"Effects"), null_mut(), None, Some(pbEffects));
    t[139] = pushbutton(430, 348, 54, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(exitSampleEditor));
    t[140] = pushbutton(594, 348, 35, 13, 0, 0, s(c"Clr S."), null_mut(), None, Some(clearSample));
    t[141] = pushbutton(594, 360, 35, 13, 0, 0, s(c"Min."), null_mut(), None, Some(sampMinimize));
    t[142] = pushbutton(594, 373, 18, 13, 2, 4, s(c"\x01"), null_mut(), Some(sampRepeatUp), None);
    t[143] = pushbutton(611, 373, 18, 13, 2, 4, s(c"\x02"), null_mut(), Some(sampRepeatDown), None);
    t[144] = pushbutton(594, 385, 18, 13, 2, 4, s(c"\x01"), null_mut(), Some(sampReplenUp), None);
    t[145] = pushbutton(611, 385, 18, 13, 2, 4, s(c"\x02"), null_mut(), Some(sampReplenDown), None);
    t[146] = pushbutton(78, 350, 18, 13, 2, 2, s(c"\x01"), null_mut(), Some(pbSfxCyclesUp), None);
    t[147] = pushbutton(95, 350, 18, 13, 2, 2, s(c"\x02"), null_mut(), Some(pbSfxCyclesDown), None);
    t[148] = pushbutton(3, 365, 54, 16, 0, 0, s(c"Triangle"), null_mut(), None, Some(pbSfxTriangle));
    t[149] = pushbutton(59, 365, 54, 16, 0, 0, s(c"Saw"), null_mut(), None, Some(pbSfxSaw));
    t[150] = pushbutton(3, 382, 54, 16, 0, 0, s(c"Sine"), null_mut(), None, Some(pbSfxSine));
    t[151] = pushbutton(59, 382, 54, 16, 0, 0, s(c"Square"), null_mut(), None, Some(pbSfxSquare));
    t[152] = pushbutton(192, 350, 18, 13, 1, 2, s(c"\x01"), null_mut(), Some(pbSfxResoUp), None);
    t[153] = pushbutton(209, 350, 18, 13, 1, 2, s(c"\x02"), null_mut(), Some(pbSfxResoDown), None);
    t[154] = pushbutton(119, 365, 53, 16, 0, 0, s(c"lp filter"), null_mut(), None, Some(pbSfxLowPass));
    t[155] = pushbutton(174, 365, 53, 16, 0, 0, s(c"hp filter"), null_mut(), None, Some(pbSfxHighPass));
    t[156] = pushbutton(269, 350, 13, 13, 0, 0, s(c"-"), null_mut(), None, Some(pbSfxSubBass));
    t[157] = pushbutton(281, 350, 13, 13, 0, 0, s(c"+"), null_mut(), None, Some(pbSfxAddBass));
    t[158] = pushbutton(269, 367, 13, 13, 0, 0, s(c"-"), null_mut(), None, Some(pbSfxSubTreble));
    t[159] = pushbutton(281, 367, 13, 13, 0, 0, s(c"+"), null_mut(), None, Some(pbSfxAddTreble));
    t[160] = pushbutton(233, 382, 61, 16, 0, 0, s(c"Amplitude"), null_mut(), None, Some(pbSfxSetAmp));
    t[161] = pushbutton(300, 348, 50, 16, 0, 0, s(c"Undo"), null_mut(), None, Some(pbSfxUndo));
    t[162] = pushbutton(300, 365, 50, 16, 0, 0, s(c"X-Fade"), null_mut(), None, Some(sampXFade));
    t[163] = pushbutton(300, 382, 50, 16, 0, 0, s(c"Back..."), null_mut(), None, Some(hideSampleEffectsScreen));
    t[164] = pushbutton(3, 138, 52, 16, 0, 0, s(c"Clr. c.bf"), null_mut(), None, Some(clearCopyBuffer));
    t[165] = pushbutton(56, 138, 49, 16, 0, 0, s(c"Sign"), null_mut(), None, Some(sampleChangeSign));
    t[166] = pushbutton(106, 138, 49, 16, 0, 0, s(c"Echo"), null_mut(), None, Some(pbSampleEcho));
    t[167] = pushbutton(3, 155, 52, 16, 0, 0, s(c"Backw."), null_mut(), None, Some(sampleBackwards));
    t[168] = pushbutton(56, 155, 49, 16, 0, 0, s(c"B. swap"), null_mut(), None, Some(sampleByteSwap));
    t[169] = pushbutton(106, 155, 49, 16, 0, 0, s(c"Fix DC"), null_mut(), None, Some(fixDC));
    t[170] = pushbutton(161, 121, 60, 16, 0, 0, s(c"Copy ins."), null_mut(), None, Some(copyInstr));
    t[171] = pushbutton(222, 121, 66, 16, 0, 0, s(c"Copy smp."), null_mut(), None, Some(copySmp));
    t[172] = pushbutton(161, 138, 60, 16, 0, 0, s(c"Xchg ins."), null_mut(), None, Some(xchgInstr));
    t[173] = pushbutton(222, 138, 66, 16, 0, 0, s(c"Xchg smp."), null_mut(), None, Some(xchgSmp));
    t[174] = pushbutton(161, 155, 60, 16, 0, 0, s(c"Resample"), null_mut(), None, Some(pbSampleResample));
    t[175] = pushbutton(222, 155, 66, 16, 0, 0, s(c"Mix smp."), null_mut(), None, Some(pbSampleMix));
    t[176] = pushbutton(200, 175, 23, 12, 0, 0, s(c"\x05"), null_mut(), None, Some(volPreDef1));
    t[177] = pushbutton(222, 175, 24, 12, 0, 0, s(c"\x06"), null_mut(), None, Some(volPreDef2));
    t[178] = pushbutton(245, 175, 24, 12, 0, 0, s(c"\x07"), null_mut(), None, Some(volPreDef3));
    t[179] = pushbutton(268, 175, 24, 12, 0, 0, s(c"\x08"), null_mut(), None, Some(volPreDef4));
    t[180] = pushbutton(291, 175, 24, 12, 0, 0, s(c"\x09"), null_mut(), None, Some(volPreDef5));
    t[181] = pushbutton(314, 175, 24, 12, 0, 0, s(c"\x0a"), null_mut(), None, Some(volPreDef6));
    t[182] = pushbutton(200, 262, 23, 12, 0, 0, s(c"\x05"), null_mut(), None, Some(panPreDef1));
    t[183] = pushbutton(222, 262, 24, 12, 0, 0, s(c"\x06"), null_mut(), None, Some(panPreDef2));
    t[184] = pushbutton(245, 262, 24, 12, 0, 0, s(c"\x07"), null_mut(), None, Some(panPreDef3));
    t[185] = pushbutton(268, 262, 24, 12, 0, 0, s(c"\x08"), null_mut(), None, Some(panPreDef4));
    t[186] = pushbutton(291, 262, 24, 12, 0, 0, s(c"\x09"), null_mut(), None, Some(panPreDef5));
    t[187] = pushbutton(314, 262, 24, 12, 0, 0, s(c"\x0a"), null_mut(), None, Some(panPreDef6));
    t[188] = pushbutton(570, 276, 59, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(exitInstEditor));
    t[189] = pushbutton(341, 175, 47, 16, 1, 4, s(c"Add"), null_mut(), Some(volEnvAdd), None);
    t[190] = pushbutton(389, 175, 46, 16, 1, 4, s(c"Del"), null_mut(), Some(volEnvDel), None);
    t[191] = pushbutton(398, 204, 19, 13, 1, 4, s(c"\x01"), null_mut(), Some(volEnvSusUp), None);
    t[192] = pushbutton(416, 204, 19, 13, 1, 4, s(c"\x02"), null_mut(), Some(volEnvSusDown), None);
    t[193] = pushbutton(398, 231, 19, 13, 1, 4, s(c"\x01"), null_mut(), Some(volEnvRepSUp), None);
    t[194] = pushbutton(416, 231, 19, 13, 1, 4, s(c"\x02"), null_mut(), Some(volEnvRepSDown), None);
    t[195] = pushbutton(398, 245, 19, 13, 1, 4, s(c"\x01"), null_mut(), Some(volEnvRepEUp), None);
    t[196] = pushbutton(416, 245, 19, 13, 1, 4, s(c"\x02"), null_mut(), Some(volEnvRepEDown), None);
    t[197] = pushbutton(341, 262, 47, 16, 1, 4, s(c"Add"), null_mut(), Some(panEnvAdd), None);
    t[198] = pushbutton(389, 262, 46, 16, 1, 4, s(c"Del"), null_mut(), Some(panEnvDel), None);
    t[199] = pushbutton(398, 291, 19, 13, 1, 4, s(c"\x01"), null_mut(), Some(panEnvSusUp), None);
    t[200] = pushbutton(416, 291, 19, 13, 1, 4, s(c"\x02"), null_mut(), Some(panEnvSusDown), None);
    t[201] = pushbutton(398, 318, 19, 13, 1, 4, s(c"\x01"), null_mut(), Some(panEnvRepSUp), None);
    t[202] = pushbutton(416, 318, 19, 13, 1, 4, s(c"\x02"), null_mut(), Some(panEnvRepSDown), None);
    t[203] = pushbutton(398, 332, 19, 13, 1, 4, s(c"\x01"), null_mut(), Some(panEnvRepEUp), None);
    t[204] = pushbutton(416, 332, 19, 13, 1, 4, s(c"\x02"), null_mut(), Some(panEnvRepEDown), None);
    t[205] = pushbutton(521, 175, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(volDown), None);
    t[206] = pushbutton(606, 175, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(volUp), None);
    t[207] = pushbutton(521, 189, 23, 13, 2, 4, s(c"\x03"), null_mut(), Some(panDown), None);
    t[208] = pushbutton(606, 189, 23, 13, 2, 4, s(c"\x04"), null_mut(), Some(panUp), None);
    t[209] = pushbutton(521, 203, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(ftuneDown), None);
    t[210] = pushbutton(606, 203, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(ftuneUp), None);
    t[211] = pushbutton(521, 220, 23, 13, 2, 4, s(c"\x03"), null_mut(), Some(fadeoutDown), None);
    t[212] = pushbutton(606, 220, 23, 13, 2, 4, s(c"\x04"), null_mut(), Some(fadeoutUp), None);
    t[213] = pushbutton(521, 234, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(vibSpeedDown), None);
    t[214] = pushbutton(606, 234, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(vibSpeedUp), None);
    t[215] = pushbutton(521, 248, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(vibDepthDown), None);
    t[216] = pushbutton(606, 248, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(vibDepthUp), None);
    t[217] = pushbutton(521, 262, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(vibSweepDown), None);
    t[218] = pushbutton(606, 262, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(vibSweepUp), None);
    t[219] = pushbutton(441, 312, 94, 16, 1, 4, s(c"Octave up"), null_mut(), Some(relativeNoteOctUp), None);
    t[220] = pushbutton(536, 312, 93, 16, 1, 4, s(c"Halftone up"), null_mut(), Some(relativeNoteUp), None);
    t[221] = pushbutton(441, 329, 94, 16, 1, 4, s(c"Octave down"), null_mut(), Some(relativeNoteOctDown), None);
    t[222] = pushbutton(536, 329, 93, 16, 1, 4, s(c"Halftone down"), null_mut(), Some(relativeNoteDown), None);
    t[223] = pushbutton(172, 130, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(midiChDown), None);
    t[224] = pushbutton(265, 130, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(midiChUp), None);
    t[225] = pushbutton(172, 144, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(midiPrgDown), None);
    t[226] = pushbutton(265, 144, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(midiPrgUp), None);
    t[227] = pushbutton(172, 158, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(midiBendDown), None);
    t[228] = pushbutton(265, 158, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(midiBendUp), None);
    t[229] = pushbutton(139, 155, 74, 16, 0, 0, s(c"Calculate"), null_mut(), None, Some(pbTrimCalc));
    t[230] = pushbutton(214, 155, 74, 16, 0, 0, s(c"Trim"), null_mut(), None, Some(pbTrimDoTrim));
    t[231] = pushbutton(3, 104, 104, 16, 0, 0, s(c"Reset config"), null_mut(), None, Some(resetConfig));
    t[232] = pushbutton(3, 121, 104, 16, 0, 0, s(c"Load config"), null_mut(), None, Some(loadConfig2));
    t[233] = pushbutton(3, 138, 104, 16, 0, 0, s(c"Save config"), null_mut(), None, Some(saveConfig2));
    t[234] = pushbutton(3, 155, 104, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(exitConfigScreen));
    t[235] = pushbutton(326, 2, 57, 13, 0, 0, s(c"Re-scan"), null_mut(), None, Some(rescanAudioDevices));
    t[236] = pushbutton(365, 16, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(scrollAudOutputDevListUp), None);
    t[237] = pushbutton(365, 72, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(scrollAudOutputDevListDown), None);
    t[238] = pushbutton(365, 103, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(scrollAudInputDevListUp), None);
    t[239] = pushbutton(365, 137, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(scrollAudInputDevListDown), None);
    t[240] = pushbutton(522, 117, 21, 13, 1, 4, s(c"\x03"), null_mut(), Some(configAmpDown), None);
    t[241] = pushbutton(608, 117, 21, 13, 1, 4, s(c"\x04"), null_mut(), Some(configAmpUp), None);
    t[242] = pushbutton(522, 143, 21, 13, 1, 0, s(c"\x03"), null_mut(), Some(configMasterVolDown), None);
    t[243] = pushbutton(608, 143, 21, 13, 1, 0, s(c"\x04"), null_mut(), Some(configMasterVolUp), None);
    t[244] = pushbutton(513, 15, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(configPalRDown), None);
    t[245] = pushbutton(606, 15, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(configPalRUp), None);
    t[246] = pushbutton(513, 29, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(configPalGDown), None);
    t[247] = pushbutton(606, 29, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(configPalGUp), None);
    t[248] = pushbutton(513, 43, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(configPalBDown), None);
    t[249] = pushbutton(606, 43, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(configPalBUp), None);
    t[250] = pushbutton(513, 71, 23, 13, 1, 4, s(c"\x03"), null_mut(), Some(configPalContDown), None);
    t[251] = pushbutton(606, 71, 23, 13, 1, 4, s(c"\x04"), null_mut(), Some(configPalContUp), None);
    t[252] = pushbutton(370, 120, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(configQuantizeUp), None);
    t[253] = pushbutton(387, 120, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(configQuantizeDown), None);
    t[254] = pushbutton(594, 106, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(configMIDIChnUp), None);
    t[255] = pushbutton(611, 106, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(configMIDIChnDown), None);
    t[256] = pushbutton(594, 120, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(configMIDITransUp), None);
    t[257] = pushbutton(611, 120, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(configMIDITransDown), None);
    t[258] = pushbutton(556, 158, 22, 13, 1, 4, s(c"\x03"), null_mut(), Some(configMIDISensDown), None);
    t[259] = pushbutton(607, 158, 22, 13, 1, 4, s(c"\x04"), null_mut(), Some(configMIDISensUp), None);
    t[260] = pushbutton(483, 2, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(scrollMidiInputDevListUp), None);
    t[261] = pushbutton(483, 158, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(scrollMidiInputDevListDown), None);
    t[262] = pushbutton(70, 2, 58, 16, 0, 0, s(c"Save"), null_mut(), None, Some(pbDiskOpSave));
    t[263] = pushbutton(70, 19, 58, 16, 0, 0, s(c"Delete"), null_mut(), None, Some(pbDiskOpDelete));
    t[264] = pushbutton(70, 36, 58, 16, 0, 0, s(c"Rename"), null_mut(), None, Some(pbDiskOpRename));
    t[265] = pushbutton(70, 53, 58, 16, 0, 0, s(c"Make dir."), null_mut(), None, Some(pbDiskOpMakeDir));
    t[266] = pushbutton(70, 70, 58, 16, 0, 0, s(c"Refresh"), null_mut(), None, Some(pbDiskOpRefresh));
    t[267] = pushbutton(70, 87, 58, 16, 0, 0, s(c"Set path"), null_mut(), None, Some(pbDiskOpSetPath));
    t[268] = pushbutton(70, 121, 58, 19, 0, 0, s(c"Exit"), null_mut(), None, Some(pbDiskOpExit));
    #[cfg(not(windows))]
    {
        t[269] = pushbutton(134, 2, 31, 13, 0, 0, s(c"../"), null_mut(), None, Some(pbDiskOpParent));
        t[270] = pushbutton(134, 16, 31, 12, 0, 0, s(c"/"), null_mut(), None, Some(pbDiskOpRoot));
    }
    #[cfg(windows)]
    {
        // (DISKOP_PARENT_STRING; the drive captions are set at run time)
        t[269] = pushbutton(134, 2, 31, 13, 0, 0, s(c"\x0B"), null_mut(), None, Some(pbDiskOpParent));
        t[270] = pushbutton(134, 16, 31, 12, 0, 0, s(c"\\"), null_mut(), None, Some(pbDiskOpRoot));
        let drives: [unsafe fn(); 8] = [
            pbDiskOpDrive1, pbDiskOpDrive2, pbDiskOpDrive3, pbDiskOpDrive4,
            pbDiskOpDrive5, pbDiskOpDrive6, pbDiskOpDrive7, pbDiskOpDrive8,
        ];
        let mut i = 0;
        while i < 8 {
            t[271 + i] = pushbutton(134, 29 + 14 * i as u16, 31, 13, 0, 0, null_mut(), null_mut(), None, Some(drives[i]));
            i += 1;
        }
    }
    t[271 + D] = pushbutton(335, 2, 18, 13, 1, 3, s(c"\x01"), null_mut(), Some(pbDiskOpListUp), None);
    t[272 + D] = pushbutton(335, 158, 18, 13, 1, 3, s(c"\x02"), null_mut(), Some(pbDiskOpListDown), None);
    t[273 + D] = pushbutton(3, 111, 53, 43, 0, 0, s(c"Export"), null_mut(), None, Some(pbWavRender));
    t[274 + D] = pushbutton(3, 155, 53, 16, 0, 0, s(c"Exit"), null_mut(), None, Some(pbWavExit));
    t[275 + D] = pushbutton(253, 114, 18, 13, 1, 6, s(c"\x01"), null_mut(), Some(pbWavFreqUp), None);
    t[276 + D] = pushbutton(270, 114, 18, 13, 1, 6, s(c"\x02"), null_mut(), Some(pbWavFreqDown), None);
    t[277 + D] = pushbutton(253, 128, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbWavAmpUp), None);
    t[278 + D] = pushbutton(270, 128, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbWavAmpDown), None);
    t[279 + D] = pushbutton(138, 142, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbWavSongStartUp), None);
    t[280 + D] = pushbutton(155, 142, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbWavSongStartDown), None);
    t[281 + D] = pushbutton(253, 142, 18, 13, 1, 4, s(c"\x01"), null_mut(), Some(pbWavSongEndUp), None);
    t[282 + D] = pushbutton(270, 142, 18, 13, 1, 4, s(c"\x02"), null_mut(), Some(pbWavSongEndDown), None);
    t
}

pub static mut pushButtons: [PushButton; NUM_PUSHBUTTONS] = pushButtons_table();

const fn scrollbar(x: u16, y: u16, w: u16, h: u16, kind: u8, thumbType: u8, callbackFunc: Option<unsafe fn(pos: u32)>) -> ScrollBar {
    let mut e: ScrollBar = unsafe { std::mem::zeroed() };
    e.x = x;
    e.y = y;
    e.w = w;
    e.h = h;
    e.r#type = kind;
    e.thumbType = thumbType;
    e.callbackFunc = callbackFunc;
    e
}

/// The scrollBars table as defined (the static below starts as this).
pub(crate) const fn scrollBars_table() -> [ScrollBar; NUM_SCROLLBARS] {
    let mut t: [ScrollBar; NUM_SCROLLBARS] = unsafe { std::mem::zeroed() };
    t[3] = scrollbar(55, 15, 18, 21, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(sbPosEdPos));
    t[4] = scrollbar(566, 112, 18, 28, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(sbSmpBankPos));
    t[5] = scrollbar(28, 385, 576, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(setChannelScrollPos));
    t[6] = scrollbar(611, 15, 18, 143, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(helpScrollSetPos));
    t[7] = scrollbar(26, 331, 580, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(scrollSampleData));
    t[8] = scrollbar(544, 175, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setVolumeScroll));
    t[9] = scrollbar(544, 189, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setPanningScroll));
    t[10] = scrollbar(544, 203, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setFinetuneScroll));
    t[11] = scrollbar(544, 220, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setFadeoutScroll));
    t[12] = scrollbar(544, 234, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setVibSpeedScroll));
    t[13] = scrollbar(544, 248, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setVibDepthScroll));
    t[14] = scrollbar(544, 262, 62, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(setVibSweepScroll));
    t[15] = scrollbar(195, 130, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbMidiChPos));
    t[16] = scrollbar(195, 144, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbMidiPrgPos));
    t[17] = scrollbar(195, 158, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbMidiBendPos));
    t[18] = scrollbar(365, 29, 18, 43, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(sbAudOutputSetPos));
    t[19] = scrollbar(365, 116, 18, 21, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(sbAudInputSetPos));
    t[20] = scrollbar(543, 117, 65, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbAmp));
    t[21] = scrollbar(543, 143, 65, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbMasterVol));
    t[22] = scrollbar(536, 15, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbPalRPos));
    t[23] = scrollbar(536, 29, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbPalGPos));
    t[24] = scrollbar(536, 43, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbPalBPos));
    t[25] = scrollbar(536, 71, 70, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbPalContrastPos));
    t[26] = scrollbar(578, 158, 29, 13, SCROLLBAR_HORIZONTAL, SCROLLBAR_FIXED_THUMB_SIZE, Some(sbMIDISens));
    t[27] = scrollbar(483, 15, 18, 143, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(sbMidiInputSetPos));
    t[28] = scrollbar(335, 15, 18, 143, SCROLLBAR_VERTICAL, SCROLLBAR_DYNAMIC_THUMB_SIZE, Some(sbDiskOpSetPos));
    t
}

pub static mut scrollBars: [ScrollBar; NUM_SCROLLBARS] = scrollBars_table();

const fn textbox(x: u16, y: u16, w: u16, h: u8, tx: u8, ty: u8, maxChars: u16, rightMouseButton: bool, changeMouseCursor: bool) -> TextBox {
    let mut e: TextBox = unsafe { std::mem::zeroed() };
    e.x = x;
    e.y = y;
    e.w = w;
    e.h = h;
    e.tx = tx;
    e.ty = ty;
    e.maxChars = maxChars;
    e.rightMouseButton = rightMouseButton;
    e.changeMouseCursor = changeMouseCursor;
    e
}

/// The textBoxes table as defined (the static below starts as this).
pub(crate) const fn textBoxes_table() -> [TextBox; NUM_TEXTBOXES] {
    let mut t: [TextBox; NUM_TEXTBOXES] = unsafe { std::mem::zeroed() };
    t[1] = textbox(446, 5, 140, 10, 1, 0, 22, true, false);
    t[2] = textbox(446, 16, 140, 10, 1, 0, 22, true, false);
    t[3] = textbox(446, 27, 140, 10, 1, 0, 22, true, false);
    t[4] = textbox(446, 38, 140, 10, 1, 0, 22, true, false);
    t[5] = textbox(446, 49, 140, 10, 1, 0, 22, true, false);
    t[6] = textbox(446, 60, 140, 10, 1, 0, 22, true, false);
    t[7] = textbox(446, 71, 140, 10, 1, 0, 22, true, false);
    t[8] = textbox(446, 82, 140, 10, 1, 0, 22, true, false);
    t[9] = textbox(446, 99, 116, 10, 1, 0, 22, true, false);
    t[10] = textbox(446, 110, 116, 10, 1, 0, 22, true, false);
    t[11] = textbox(446, 121, 116, 10, 1, 0, 22, true, false);
    t[12] = textbox(446, 132, 116, 10, 1, 0, 22, true, false);
    t[13] = textbox(446, 143, 116, 10, 1, 0, 22, true, false);
    t[14] = textbox(424, 158, 160, 12, 2, 1, 20, false, true);
    t[15] = textbox(31, 158, 134, 12, 2, 1, PATH_MAX, false, true); // (the Disk Op file name)
    t[16] = textbox(486, 16, 143, 12, 2, 1, 80, false, true);
    t[17] = textbox(486, 31, 143, 12, 2, 1, 80, false, true);
    t[18] = textbox(486, 46, 143, 12, 2, 1, 80, false, true);
    t[19] = textbox(486, 61, 143, 12, 2, 1, 80, false, true);
    t[20] = textbox(486, 76, 143, 12, 2, 1, 80, false, true);
    t
}

pub static mut textBoxes: [TextBox; NUM_TEXTBOXES] = textBoxes_table();
