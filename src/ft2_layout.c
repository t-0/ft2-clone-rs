// Layouts of C structs that Rust code shares, for ft2_layout.rs to check
// against the Rust definitions (at startup and in tests). Each table is
// { sizeof, offsetof(field) for every field in declaration order }.

#include <stddef.h>
#include "ft2_header.h"
#include "ft2_structs.h"
#include "ft2_audio.h"
#include "ft2_hpc.h"
#include "ft2_replayer.h"
#include "ft2_bmp.h"
#include "ft2_gui.h"
#include "ft2_config.h"
#include "ft2_sampling.h"
#include "ft2_audioselector.h"
#include "ft2_sysreqs.h"
#include "ft2_keyboard.h"
#include "ft2_palette.h"
#include "ft2_diskop.h"
#include "ft2_pushbuttons.h"
#include "ft2_radiobuttons.h"
#include "ft2_checkboxes.h"
#include "ft2_video.h"
#include "ft2_mouse.h"
#include "ft2_config.h"
#include "ft2_sample_ed.h"
#include "ft2_textboxes.h"
#include "ft2_scrollbars.h"
#include "ft2_wav_renderer.h"
#include "ft2_midi.h"

const size_t ft2_editorLayout[] =
{
	sizeof (editor_t),
	offsetof(editor_t, binaryPathU),
	offsetof(editor_t, tmpFilenameU),
	offsetof(editor_t, tmpInstrFilenameU),
	offsetof(editor_t, configFileLocationU),
	offsetof(editor_t, audioDevConfigFileLocationU),
	offsetof(editor_t, midiConfigFileLocationU),
	offsetof(editor_t, mainLoopOngoing),
	offsetof(editor_t, busy),
	offsetof(editor_t, scopeThreadBusy),
	offsetof(editor_t, programRunning),
	offsetof(editor_t, wavIsRendering),
	offsetof(editor_t, wavReachedEndFlag),
	offsetof(editor_t, stopWavRender),
	offsetof(editor_t, updateCurSmp),
	offsetof(editor_t, updateCurInstr),
	offsetof(editor_t, diskOpReadDir),
	offsetof(editor_t, diskOpReadDone),
	offsetof(editor_t, updateWindowTitle),
	offsetof(editor_t, loadMusicEvent),
	offsetof(editor_t, wavRendererFileHandle),
	offsetof(editor_t, autoPlayOnDrop),
	offsetof(editor_t, trimThreadWasDone),
	offsetof(editor_t, throwExit),
	offsetof(editor_t, editTextFlag),
	offsetof(editor_t, copyMaskEnable),
	offsetof(editor_t, diskOpReadOnOpen),
	offsetof(editor_t, samplingAudioFlag),
	offsetof(editor_t, editSampleFlag),
	offsetof(editor_t, instrBankSwapped),
	offsetof(editor_t, channelMuted),
	offsetof(editor_t, NI_Play),
	offsetof(editor_t, curPlayInstr),
	offsetof(editor_t, curPlaySmp),
	offsetof(editor_t, curSmpChannel),
	offsetof(editor_t, currPanEnvPoint),
	offsetof(editor_t, currVolEnvPoint),
	offsetof(editor_t, copyMask),
	offsetof(editor_t, pasteMask),
	offsetof(editor_t, transpMask),
	offsetof(editor_t, smpEd_NoteNr),
	offsetof(editor_t, instrBankOffset),
	offsetof(editor_t, sampleBankOffset),
	offsetof(editor_t, srcInstr),
	offsetof(editor_t, curInstr),
	offsetof(editor_t, srcSmp),
	offsetof(editor_t, curSmp),
	offsetof(editor_t, currHelpScreen),
	offsetof(editor_t, currConfigScreen),
	offsetof(editor_t, textCursorBlinkCounter),
	offsetof(editor_t, keyOnTab),
	offsetof(editor_t, editRowSkip),
	offsetof(editor_t, curOctave),
	offsetof(editor_t, sampleSaveMode),
	offsetof(editor_t, moduleSaveMode),
	offsetof(editor_t, ptnJumpPos),
	offsetof(editor_t, globalVolume),
	offsetof(editor_t, songPos),
	offsetof(editor_t, row),
	offsetof(editor_t, tmpPattern),
	offsetof(editor_t, editPattern),
	offsetof(editor_t, BPM),
	offsetof(editor_t, speed),
	offsetof(editor_t, tick),
	offsetof(editor_t, ptnCursorY),
	offsetof(editor_t, keyOffNr),
	offsetof(editor_t, keyOffTime),
	offsetof(editor_t, framesPassed),
	offsetof(editor_t, wavRendererTime)
};

const size_t ft2_uiLayout[] =
{
	sizeof (ui_t),
	offsetof(ui_t, setMouseBusy),
	offsetof(ui_t, setMouseIdle),
	offsetof(ui_t, sysReqEnterPressed),
	offsetof(ui_t, extendedPatternEditor),
	offsetof(ui_t, sysReqShown),
	offsetof(ui_t, instrSwitcherShown),
	offsetof(ui_t, aboutScreenShown),
	offsetof(ui_t, helpScreenShown),
	offsetof(ui_t, configScreenShown),
	offsetof(ui_t, scopesShown),
	offsetof(ui_t, diskOpShown),
	offsetof(ui_t, nibblesShown),
	offsetof(ui_t, transposeShown),
	offsetof(ui_t, instEditorExtShown),
	offsetof(ui_t, sampleEditorExtShown),
	offsetof(ui_t, advEditShown),
	offsetof(ui_t, wavRendererShown),
	offsetof(ui_t, trimScreenShown),
	offsetof(ui_t, drawBPMFlag),
	offsetof(ui_t, drawSpeedFlag),
	offsetof(ui_t, drawGlobVolFlag),
	offsetof(ui_t, drawPosEdFlag),
	offsetof(ui_t, drawPattNumLenFlag),
	offsetof(ui_t, updatePosSections),
	offsetof(ui_t, updatePosEdScrollBar),
	offsetof(ui_t, oldTopLeftScreen),
	offsetof(ui_t, patternEditorShown),
	offsetof(ui_t, instEditorShown),
	offsetof(ui_t, sampleEditorShown),
	offsetof(ui_t, sampleEditorEffectsShown),
	offsetof(ui_t, pattChanScrollShown),
	offsetof(ui_t, leftLoopPinMoving),
	offsetof(ui_t, rightLoopPinMoving),
	offsetof(ui_t, drawReplayerPianoFlag),
	offsetof(ui_t, drawPianoFlag),
	offsetof(ui_t, updatePatternEditor),
	offsetof(ui_t, channelOffset),
	offsetof(ui_t, numChannelsShown),
	offsetof(ui_t, maxVisibleChannels),
	offsetof(ui_t, patternChannelWidth),
	offsetof(ui_t, sampleDataOrLoopDrag),
	offsetof(ui_t, _aboutScreenShown),
	offsetof(ui_t, _helpScreenShown),
	offsetof(ui_t, _configScreenShown),
	offsetof(ui_t, _diskOpShown),
	offsetof(ui_t, _nibblesShown),
	offsetof(ui_t, _transposeShown),
	offsetof(ui_t, _instEditorShown),
	offsetof(ui_t, _instEditorExtShown),
	offsetof(ui_t, _sampleEditorExtShown),
	offsetof(ui_t, _sampleEditorEffectsShown),
	offsetof(ui_t, _patternEditorShown),
	offsetof(ui_t, _sampleEditorShown),
	offsetof(ui_t, _advEditShown),
	offsetof(ui_t, _wavRendererShown),
	offsetof(ui_t, _trimScreenShown)
};

const size_t ft2_cursorLayout[] =
{
	sizeof (cursor_t),
	offsetof(cursor_t, ch),
	offsetof(cursor_t, object)
};

const size_t ft2_voiceLayout[] =
{
	sizeof (voice_t),
	offsetof(voice_t, base8), offsetof(voice_t, revBase8), offsetof(voice_t, base16), offsetof(voice_t, revBase16),
	offsetof(voice_t, active), offsetof(voice_t, samplingBackwards), offsetof(voice_t, isFadeOutVoice), offsetof(voice_t, hasLooped),
	offsetof(voice_t, mixFuncOffset), offsetof(voice_t, panning), offsetof(voice_t, loopType),
	offsetof(voice_t, scopeVolume),
	offsetof(voice_t, position), offsetof(voice_t, sampleEnd), offsetof(voice_t, loopStart), offsetof(voice_t, loopLength),
	offsetof(voice_t, volumeRampLength),
	offsetof(voice_t, positionFrac), offsetof(voice_t, delta), offsetof(voice_t, scopeDelta),
	offsetof(voice_t, leftEdgeTaps8), offsetof(voice_t, leftEdgeTaps16),
	offsetof(voice_t, fSincLUT),
	offsetof(voice_t, fVolume), offsetof(voice_t, fCurrVolumeL), offsetof(voice_t, fCurrVolumeR),
	offsetof(voice_t, fVolumeLDelta), offsetof(voice_t, fVolumeRDelta),
	offsetof(voice_t, fTargetVolumeL), offsetof(voice_t, fTargetVolumeR)
};

const size_t ft2_hpcFreqLayout[] =
{
	sizeof (hpcFreq_t),
	offsetof(hpcFreq_t, freq64), offsetof(hpcFreq_t, dFreqMulMicro), offsetof(hpcFreq_t, dFreqMulMs)
};

const size_t ft2_hpcLayout[] =
{
	sizeof (hpc_t),
	offsetof(hpc_t, durationInt), offsetof(hpc_t, durationFrac),
	offsetof(hpc_t, endTimeInt), offsetof(hpc_t, endTimeFrac),
	offsetof(hpc_t, frameCounter), offsetof(hpc_t, resetFrame)
};

const size_t ft2_sampleLayout[] =
{
	sizeof (sample_t),
	offsetof(sample_t, name),
	offsetof(sample_t, isFixed),
	offsetof(sample_t, finetune),
	offsetof(sample_t, relativeNote),
	offsetof(sample_t, dataPtr),
	offsetof(sample_t, origDataPtr),
	offsetof(sample_t, volume),
	offsetof(sample_t, flags),
	offsetof(sample_t, panning),
	offsetof(sample_t, length),
	offsetof(sample_t, loopStart),
	offsetof(sample_t, loopLength),
	offsetof(sample_t, leftEdgeTapSamples8),
	offsetof(sample_t, leftEdgeTapSamples16),
	offsetof(sample_t, fixedSmp),
	offsetof(sample_t, fixedPos)
};

const size_t ft2_instrLayout[] =
{
	sizeof (instr_t),
	offsetof(instr_t, midiOn),
	offsetof(instr_t, mute),
	offsetof(instr_t, midiChannel),
	offsetof(instr_t, note2SampleLUT),
	offsetof(instr_t, volEnvLength),
	offsetof(instr_t, panEnvLength),
	offsetof(instr_t, volEnvSustain),
	offsetof(instr_t, volEnvLoopStart),
	offsetof(instr_t, volEnvLoopEnd),
	offsetof(instr_t, panEnvSustain),
	offsetof(instr_t, panEnvLoopStart),
	offsetof(instr_t, panEnvLoopEnd),
	offsetof(instr_t, volEnvFlags),
	offsetof(instr_t, panEnvFlags),
	offsetof(instr_t, autoVibType),
	offsetof(instr_t, autoVibSweep),
	offsetof(instr_t, autoVibDepth),
	offsetof(instr_t, autoVibRate),
	offsetof(instr_t, fadeout),
	offsetof(instr_t, volEnvPoints),
	offsetof(instr_t, panEnvPoints),
	offsetof(instr_t, midiProgram),
	offsetof(instr_t, midiBend),
	offsetof(instr_t, numSamples),
	offsetof(instr_t, smp)
};

const size_t ft2_channelLayout[] =
{
	sizeof (channel_t),
	offsetof(channel_t, dontRenderThisChannel),
	offsetof(channel_t, keyOff),
	offsetof(channel_t, channelOff),
	offsetof(channel_t, mute),
	offsetof(channel_t, semitonePortaMode),
	offsetof(channel_t, status),
	offsetof(channel_t, tmpStatus),
	offsetof(channel_t, relativeNote),
	offsetof(channel_t, finetune),
	offsetof(channel_t, smpNum),
	offsetof(channel_t, instrNum),
	offsetof(channel_t, efxData),
	offsetof(channel_t, efx),
	offsetof(channel_t, sampleOffset),
	offsetof(channel_t, tremorParam),
	offsetof(channel_t, tremorPos),
	offsetof(channel_t, globVolSlideSpeed),
	offsetof(channel_t, panningSlideSpeed),
	offsetof(channel_t, vibTremCtrl),
	offsetof(channel_t, portamentoDirection),
	offsetof(channel_t, vibratoPos),
	offsetof(channel_t, tremoloPos),
	offsetof(channel_t, vibratoSpeed),
	offsetof(channel_t, vibratoDepth),
	offsetof(channel_t, tremoloSpeed),
	offsetof(channel_t, tremoloDepth),
	offsetof(channel_t, patternLoopStartRow),
	offsetof(channel_t, patternLoopCounter),
	offsetof(channel_t, volSlideSpeed),
	offsetof(channel_t, fVolSlideUpSpeed),
	offsetof(channel_t, fVolSlideDownSpeed),
	offsetof(channel_t, fPitchSlideUpSpeed),
	offsetof(channel_t, fPitchSlideDownSpeed),
	offsetof(channel_t, efPitchSlideUpSpeed),
	offsetof(channel_t, efPitchSlideDownSpeed),
	offsetof(channel_t, pitchSlideUpSpeed),
	offsetof(channel_t, pitchSlideDownSpeed),
	offsetof(channel_t, noteRetrigSpeed),
	offsetof(channel_t, noteRetrigCounter),
	offsetof(channel_t, noteRetrigVol),
	offsetof(channel_t, volColumnVol),
	offsetof(channel_t, noteNum),
	offsetof(channel_t, panEnvPos),
	offsetof(channel_t, autoVibPos),
	offsetof(channel_t, volEnvPos),
	offsetof(channel_t, realVol),
	offsetof(channel_t, oldVol),
	offsetof(channel_t, outVol),
	offsetof(channel_t, oldPan),
	offsetof(channel_t, outPan),
	offsetof(channel_t, finalPan),
	offsetof(channel_t, midiPitch),
	offsetof(channel_t, volEnvDelta),
	offsetof(channel_t, volEnvValue),
	offsetof(channel_t, panEnvDelta),
	offsetof(channel_t, panEnvValue),
	offsetof(channel_t, outPeriod),
	offsetof(channel_t, realPeriod),
	offsetof(channel_t, finalPeriod),
	offsetof(channel_t, copyOfInstrAndNote),
	offsetof(channel_t, portamentoTargetPeriod),
	offsetof(channel_t, portamentoSpeed),
	offsetof(channel_t, volEnvTick),
	offsetof(channel_t, panEnvTick),
	offsetof(channel_t, autoVibAmp),
	offsetof(channel_t, autoVibSweep),
	offsetof(channel_t, midiVibDepth),
	offsetof(channel_t, fadeoutVol),
	offsetof(channel_t, fadeoutSpeed),
	offsetof(channel_t, smpStartPos),
	offsetof(channel_t, fFinalVol),
	offsetof(channel_t, smpPtr),
	offsetof(channel_t, instrPtr)
};

const size_t ft2_songLayout[] =
{
	sizeof (song_t),
	offsetof(song_t, pBreakFlag),
	offsetof(song_t, posJumpFlag),
	offsetof(song_t, isModified),
	offsetof(song_t, name),
	offsetof(song_t, instrName),
	offsetof(song_t, curReplayerTick),
	offsetof(song_t, curReplayerRow),
	offsetof(song_t, curReplayerSongPos),
	offsetof(song_t, curReplayerPattNum),
	offsetof(song_t, pattDelTime),
	offsetof(song_t, pattDelTime2),
	offsetof(song_t, pBreakPos),
	offsetof(song_t, orders),
	offsetof(song_t, songPos),
	offsetof(song_t, pattNum),
	offsetof(song_t, row),
	offsetof(song_t, currNumRows),
	offsetof(song_t, songLength),
	offsetof(song_t, songLoopStart),
	offsetof(song_t, BPM),
	offsetof(song_t, speed),
	offsetof(song_t, initialSpeed),
	offsetof(song_t, globalVolume),
	offsetof(song_t, tick),
	offsetof(song_t, numChannels),
	offsetof(song_t, playbackSeconds),
	offsetof(song_t, playbackSecondsFrac56fp)
};

const size_t ft2_syncedChannelLayout[] =
{
	sizeof (syncedChannel_t),
	offsetof(syncedChannel_t, status),
	offsetof(syncedChannel_t, pianoNoteNum),
	offsetof(syncedChannel_t, smpNum),
	offsetof(syncedChannel_t, instrNum),
	offsetof(syncedChannel_t, scopeVolume),
	offsetof(syncedChannel_t, period),
	offsetof(syncedChannel_t, smpStartPos)
};

const size_t ft2_audioLayout[] =
{
	sizeof (audio_t),
	offsetof(audio_t, currInputDevice),
	offsetof(audio_t, currOutputDevice),
	offsetof(audio_t, lastWorkingAudioDeviceName),
	offsetof(audio_t, inputDeviceNames),
	offsetof(audio_t, outputDeviceNames),
	offsetof(audio_t, locked),
	offsetof(audio_t, resetSyncTickTimeFlag),
	offsetof(audio_t, volumeRampingFlag),
	offsetof(audio_t, callbackOngoing),
	offsetof(audio_t, linearPeriodsFlag),
	offsetof(audio_t, rescanAudioDevicesSupported),
	offsetof(audio_t, interpolationType),
	offsetof(audio_t, inputDeviceNum),
	offsetof(audio_t, outputDeviceNum),
	offsetof(audio_t, lastWorkingAudioFreq),
	offsetof(audio_t, lastWorkingAudioBits),
	offsetof(audio_t, quickVolRampSamples),
	offsetof(audio_t, freq),
	offsetof(audio_t, tickSampleCounter),
	offsetof(audio_t, samplesPerTickInt),
	offsetof(audio_t, samplesPerTickIntTab),
	offsetof(audio_t, tickSampleCounterFrac),
	offsetof(audio_t, samplesPerTickFrac),
	offsetof(audio_t, samplesPerTickFracTab),
	offsetof(audio_t, audLatencyPerfValInt),
	offsetof(audio_t, tickTimeIntTab),
	offsetof(audio_t, audLatencyPerfValFrac),
	offsetof(audio_t, tickTimeFracTab),
	offsetof(audio_t, tickTime64),
	offsetof(audio_t, tickTime64Frac),
	offsetof(audio_t, fMixBufferL),
	offsetof(audio_t, fMixBufferR),
	offsetof(audio_t, fQuickVolRampSamplesMul),
	offsetof(audio_t, fSamplesPerTickIntMul),
	offsetof(audio_t, dev),
	offsetof(audio_t, wantFreq),
	offsetof(audio_t, haveFreq),
	offsetof(audio_t, wantSamples),
	offsetof(audio_t, haveSamples)
};

const size_t ft2_pattSyncDataLayout[] =
{
	sizeof (pattSyncData_t),
	offsetof(pattSyncData_t, pattNum),
	offsetof(pattSyncData_t, globalVolume),
	offsetof(pattSyncData_t, songPos),
	offsetof(pattSyncData_t, tick),
	offsetof(pattSyncData_t, speed),
	offsetof(pattSyncData_t, row),
	offsetof(pattSyncData_t, BPM),
	offsetof(pattSyncData_t, timestamp)
};

const size_t ft2_chSyncDataLayout[] =
{
	sizeof (chSyncData_t),
	offsetof(chSyncData_t, channels),
	offsetof(chSyncData_t, timestamp)
};

const size_t ft2_pattSyncLayout[] =
{
	sizeof (pattSync_t),
	offsetof(pattSync_t, readPos),
	offsetof(pattSync_t, writePos),
	offsetof(pattSync_t, data)
};

const size_t ft2_chSyncLayout[] =
{
	sizeof (chSync_t),
	offsetof(chSync_t, readPos),
	offsetof(chSync_t, writePos),
	offsetof(chSync_t, data)
};


const size_t ft2_sdlAudioSpecLayout[] =
{
	sizeof (SDL_AudioSpec),
	offsetof(SDL_AudioSpec, freq), offsetof(SDL_AudioSpec, format), offsetof(SDL_AudioSpec, channels),
	offsetof(SDL_AudioSpec, silence), offsetof(SDL_AudioSpec, samples), offsetof(SDL_AudioSpec, padding),
	offsetof(SDL_AudioSpec, size), offsetof(SDL_AudioSpec, callback), offsetof(SDL_AudioSpec, userdata)
};

// C constants (#defines/enums) that Rust code mirrors, checked by
// ft2_layout.rs in this order.
#include "scopes/ft2_scopes.h"
const int64_t ft2_constants[] =
{
	MAX_CHANNELS, MAX_PATTERNS, MAX_PATT_LEN, MAX_INST, MAX_SMP_PER_INST, MAX_ORDERS,
	MIN_BPM, MAX_BPM, MAX_NOTES, NOTE_OFF, NOTE_C4, C4_FREQ, TRACK_WIDTH, FT2_REF_AUDIO_RATE,
	CS_UPDATE_VOL, CF_UPDATE_PERIOD, CS_TRIGGER_VOICE, CS_UPDATE_PAN, CS_USE_QUICK_VOLRAMP,
	LOOP_DISABLED, LOOP_FORWARD, LOOP_PINGPONG, SAMPLE_16BIT, SAMPLE_STEREO,
	ENV_ENABLED, ENV_SUSTAIN, ENV_LOOP,
	PLAYMODE_IDLE, PLAYMODE_EDIT, PLAYMODE_SONG, PLAYMODE_PATT, PLAYMODE_RECSONG, PLAYMODE_RECPATT,
	SCOPE_HZ, SCOPE_FRAC_SCALE, MAX_TAPS, MIXER_FRAC_SCALE, SYNC_QUEUE_LEN, MAX_AUDIO_DEVICES,
	SCREEN_W, SCREEN_H, PAL_TRANSPR, PAL_BCKGRND, PAL_DESKTOP, PAL_FORGRND, PAL_DSKTOP2, PAL_DSKTOP1, FRAMEWORK_TYPE1,
	FONT1_CHAR_W, FONT1_CHAR_H, FONT1_WIDTH, FONT2_CHAR_W, FONT2_CHAR_H, FONT2_WIDTH,
	FONT3_CHAR_W, FONT3_CHAR_H, FONT3_WIDTH, FONT6_CHAR_W, FONT6_CHAR_H, FONT6_WIDTH,
	FONT4_CHAR_W, FONT4_CHAR_H, FONT4_WIDTH, FONT5_CHAR_W, FONT5_CHAR_H, FONT5_WIDTH, FONT7_CHAR_W, FONT7_CHAR_H, FONT7_WIDTH,
	PAL_LOOPPIN, PAL_TEXTMRK, PAL_NUM, SPRITE_LEFT_LOOP_PIN, SPRITE_RIGHT_LOOP_PIN, SPRITE_TEXT_CURSOR, SPRITE_MOUSE_POINTER, SPRITE_NUM,
	VBLANK_HZ, SAMPLE_AREA_HEIGHT, TEXT_CURSOR_BLINK_RATE, SB_POS_ED, HARDWARE_MOUSE, STRETCH_IMAGE, WINSIZE_AUTO, WINSIZE_1X, WINSIZE_2X, WINSIZE_3X, WINSIZE_4X, PIXEL_FILTER, FORCE_VSYNC_OFF,
	SDL_WINDOW_FULLSCREEN_DESKTOP, SDL_WINDOW_HIDDEN, SDL_WINDOW_MINIMIZED, SDL_WINDOW_INPUT_FOCUS, SDL_WINDOW_ALLOW_HIGHDPI, SDL_WINDOWPOS_CENTERED, SDL_RENDERER_PRESENTVSYNC, SDL_PIXELFORMAT_ARGB8888, SDL_TEXTUREACCESS_STREAMING, SDL_BLENDMODE_NONE,
	MOUSE_CURSOR_W, MOUSE_CURSOR_H,
	MOUSE_GLASS_ANI_FRAMES, MOUSE_CLOCK_ANI_FRAMES, MOUSE_MODE_NORMAL, MOUSE_MODE_DELETE, MOUSE_MODE_RENAME, MOUSE_IDLE_SHAPE_NICE,
	MOUSE_IDLE_SHAPE_UGLY, MOUSE_IDLE_SHAPE_AWFUL, MOUSE_IDLE_SHAPE_USABLE, MOUSE_IDLE_TEXT_EDIT, MOUSE_BUSY_SHAPE_CLOCK, USE_OS_MOUSE_POINTER,
	PAL_MOUSEPT, OBJECT_ID_NONE, OBJECT_NONE, OBJECT_PUSHBUTTON, OBJECT_RADIOBUTTON, OBJECT_CHECKBOX,
	OBJECT_SCROLLBAR, OBJECT_TEXTBOX, OBJECT_INSTRSWITCH, OBJECT_PATTERNMARK, OBJECT_DISKOPLIST, OBJECT_SMPDATA,
	OBJECT_PIANO, OBJECT_INSVOLENV, OBJECT_INSPANENV, SDL_BUTTON_LEFT, SDL_BUTTON_RIGHT, SDL_BUTTON_LMASK,
	SDL_BUTTON_RMASK, SDL_MOUSEBUTTONUP, sizeof (SDL_Event), offsetof(SDL_Event, button.button), NUM_TEXTBOXES,
	NUM_CHECKBOXES, CB_CONF_ACCIDENTAL, CHECKBOX_W, CHECKBOX_H, NUM_RADIOBUTTONS,
	RADIOBUTTON_W, RADIOBUTTON_H, RADIOBUTTON_CHECKED, RADIOBUTTON_PRESSED, NUM_PUSHBUTTONS,
	BUTTON_DOWN_DELAY, ARROW_UP_GFX_CHAR, ARROW_DOWN_GFX_CHAR, ARROW_LEFT_GFX_CHAR, ARROW_RIGHT_GFX_CHAR,
	SMALL_1_GFX_CHAR, SMALL_6_GFX_CHAR, DISKOP_PARENT_GFX_CHAR, NUM_SCROLLBARS, SCROLLBAR_VERTICAL,
	SCROLLBAR_DYNAMIC_THUMB_SIZE, DISKOP_ENTRY_NUM, SB_SAMPLE_LIST, SB_CHAN_SCROLL, SB_HELP_SCROLL,
	SB_SAMP_SCROLL, SB_INST_VOL, SB_INST_PAN, SB_INST_FTUNE, SB_INST_FADEOUT,
	SB_INST_VIBSPEED, SB_INST_VIBDEPTH, SB_INST_VIBSWEEP, SB_INST_EXT_MIDI_CH, SB_INST_EXT_MIDI_PRG,
	SB_INST_EXT_MIDI_BEND, SB_AUDIO_OUTPUT_SCROLL, SB_AUDIO_INPUT_SCROLL, SB_AMP_SCROLL, SB_MASTERVOL_SCROLL,
	SB_PAL_R, SB_PAL_G, SB_PAL_B, SB_PAL_CONTRAST, SB_MIDI_SENS,
	SB_MIDI_INPUT_SCROLL, SB_DISKOP_LIST, PAL_PATTEXT, PAL_BUTTONS, PAL_BTNTEXT,
	PAL_BUTTON2, PAL_BUTTON1,
	TB_INST1, TB_INST8, TB_SAMP1, TB_SAMP5, TB_SONG_NAME,
	TB_DISKOP_FILENAME, TB_CONF_DEF_MODS_DIR, TB_CONF_DEF_INSTRS_DIR, TB_CONF_DEF_SAMPS_DIR, TB_CONF_DEF_PATTS_DIR,
	TB_CONF_DEF_TRACKS_DIR, TEXT_SCROLL_VALUE, TEXTBOX_UPDATE, DISKOP_ITEM_MODULE, SDLK_RETURN,
	SDLK_ESCAPE, SDLK_BACKSPACE, SDLK_DELETE, SDLK_a, SDLK_c,
	SDLK_v, SDLK_x, SDLK_HOME, SDLK_END, SDLK_RIGHT,
	SDLK_LEFT, SDLK_KP_ENTER,
	ASK_TYPE_QUIT,
	SDL_KEYDOWN, SDL_TEXTINPUT, SDL_MOUSEBUTTONDOWN, SDL_DROPFILE,
	offsetof(SDL_Event, key.repeat), offsetof(SDL_Event, key.keysym.sym), offsetof(SDL_Event, text.text),
	PB_POSED_POS_UP, PB_POSED_POS_DOWN, PB_POSED_INS, PB_POSED_PATT_UP, PB_POSED_PATT_DOWN,
	PB_POSED_DEL, PB_POSED_LEN_UP, PB_POSED_LEN_DOWN, PB_POSED_REP_UP, PB_POSED_REP_DOWN,
	PB_BPM_UP, PB_BPM_DOWN, PB_SPEED_UP, PB_SPEED_DOWN, PB_EDITADD_UP,
	PB_EDITADD_DOWN, PB_PATT_UP, PB_PATT_DOWN, PB_PATTLEN_UP, PB_PATTLEN_DOWN,
	PB_PATT_EXPAND, PB_PATT_SHRINK, PB_LOGO, PB_BADGE, PB_ABOUT,
	PB_NIBBLES, PB_ZAP, PB_TRIM, PB_EXTEND_VIEW, PB_TRANSPOSE,
	PB_INST_ED_EXT, PB_SMP_ED_EXT, PB_ADV_EDIT, PB_ADD_CHANNELS, PB_SUB_CHANNELS,
	PB_PLAY_SONG, PB_PLAY_PATT, PB_STOP, PB_RECORD_SONG, PB_RECORD_PATT,
	PB_DISK_OP, PB_INST_ED, PB_SMP_ED, PB_CONFIG, PB_HELP,
	FRAMEWORK_TYPE2, DONT_RESTORE_SCREENS,
	AUDIO_SELECTORS_BOX_WIDTH, CB_CONF_ACCIDENTAL, CB_CONF_AUTOSAVE, CB_CONF_CHANGE_PATTLEN_INS_DEL, CB_CONF_CHANNUMS,
	CB_CONF_ENABLE_CUSTOM_POINTER, CB_CONF_FILE_OVERWRITE_WARN, CB_CONF_FORCE_VSYNC_OFF, CB_CONF_FRAMEWORK, CB_CONF_HEXCOUNT,
	CB_CONF_KILL_NOTES_AT_STOP, CB_CONF_LINECOLORS, CB_CONF_MIDI_ENABLE, CB_CONF_MIDI_REC_AFTERTOUCH, CB_CONF_MIDI_REC_ALL,
	CB_CONF_MIDI_REC_TRANS, CB_CONF_MIDI_REC_VELOC, CB_CONF_MORE_PRECISE_BPM, CB_CONF_MULTICHAN_EDIT, CB_CONF_MULTICHAN_JAZZ,
	CB_CONF_MULTICHAN_REC, CB_CONF_ORIG_FT2_PATT_LAYOUT, CB_CONF_PATT_CUT_TO_BUF, CB_CONF_PATTSTRETCH, CB_CONF_PIXEL_FILTER,
	CB_CONF_QUANTIZATION, CB_CONF_REC_KEYOFF, CB_CONF_SAMP_CUT_TO_BUF, CB_CONF_SHOW_VOLCOL, CB_CONF_SHOWZEROES,
	CB_CONF_SOFTWARE_MOUSE, CB_CONF_START_IN_FULLSCREEN, CB_CONF_STRETCH_IMAGE, CB_CONF_VOL_RAMP, CURSOR_EFX0,
	CURSOR_VOL1, CURSOR_VOL2, DEFAULT_AUDIO_FREQ, FT2_REF_AUDIO_RATE, INPUT_FREQ_44KHZ,
	INPUT_FREQ_48KHZ, INPUT_FREQ_96KHZ, INTERPOLATION_CUBIC, INTERPOLATION_DISABLED, INTERPOLATION_LINEAR,
	INTERPOLATION_QUADRATIC, INTERPOLATION_SINC16, INTERPOLATION_SINC8, MAX_AUDIO_FREQ, NUM_INTERPOLATORS,
	PB_CONFIG_AMP_DOWN, PB_CONFIG_AMP_UP, PB_CONFIG_AUDIO_INPUT_DOWN, PB_CONFIG_AUDIO_INPUT_UP, PB_CONFIG_AUDIO_OUTPUT_DOWN,
	PB_CONFIG_AUDIO_OUTPUT_UP, PB_CONFIG_AUDIO_RESCAN, PB_CONFIG_EXIT, PB_CONFIG_LOAD, PB_CONFIG_MASTVOL_DOWN,
	PB_CONFIG_MASTVOL_UP, PB_CONFIG_MIDI_INPUT_DOWN, PB_CONFIG_MIDI_INPUT_UP, PB_CONFIG_MIDICHN_DOWN, PB_CONFIG_MIDICHN_UP,
	PB_CONFIG_MIDISENS_DOWN, PB_CONFIG_MIDISENS_UP, PB_CONFIG_MIDITRANS_DOWN, PB_CONFIG_MIDITRANS_UP, PB_CONFIG_PAL_B_DOWN,
	PB_CONFIG_PAL_B_UP, PB_CONFIG_PAL_CONT_DOWN, PB_CONFIG_PAL_CONT_UP, PB_CONFIG_PAL_G_DOWN, PB_CONFIG_PAL_G_UP,
	PB_CONFIG_PAL_R_DOWN, PB_CONFIG_PAL_R_UP, PB_CONFIG_QUANTIZE_DOWN, PB_CONFIG_QUANTIZE_UP, PB_CONFIG_RESET,
	PB_CONFIG_SAVE, RB_CONFIG_AUDIO, RB_CONFIG_AUDIO_16BIT, RB_CONFIG_AUDIO_24BIT, RB_CONFIG_AUDIO_44KHZ,
	RB_CONFIG_AUDIO_48KHZ, RB_CONFIG_AUDIO_96KHZ, RB_CONFIG_AUDIO_INPUT_44KHZ, RB_CONFIG_AUDIO_INPUT_48KHZ, RB_CONFIG_AUDIO_INPUT_96KHZ,
	RB_CONFIG_AUDIO_INTRP_CUBIC, RB_CONFIG_AUDIO_INTRP_DISABLED, RB_CONFIG_AUDIO_INTRP_LINEAR, RB_CONFIG_AUDIO_INTRP_QUADRATIC, RB_CONFIG_AUDIO_INTRP_SINC16,
	RB_CONFIG_AUDIO_INTRP_SINC8, RB_CONFIG_BIGGER_LATENCY, RB_CONFIG_FILESORT_EXT, RB_CONFIG_FILESORT_NAME, RB_CONFIG_FONT_BOLD,
	RB_CONFIG_FONT_CAPITALS, RB_CONFIG_FONT_FUTURE, RB_CONFIG_FONT_LOWERCASE, RB_CONFIG_FREQ_SLIDES_AMIGA, RB_CONFIG_FREQ_SLIDES_LINEAR,
	RB_CONFIG_LAYOUT, RB_CONFIG_MAXCHAN_12, RB_CONFIG_MAXCHAN_4, RB_CONFIG_MAXCHAN_6, RB_CONFIG_MAXCHAN_8,
	RB_CONFIG_MEDIUM_LATENCY, RB_CONFIG_MIDI_INPUT, RB_CONFIG_MISCELLANEOUS, RB_CONFIG_MOUSE_AWFUL, RB_CONFIG_MOUSE_BUSY_CLOCK,
	RB_CONFIG_MOUSE_BUSY_GLASS, RB_CONFIG_MOUSE_NICE, RB_CONFIG_MOUSE_UGLY, RB_CONFIG_MOUSE_USABLE, RB_CONFIG_PAL_ARCTIC,
	RB_CONFIG_PAL_AURORA_BOREALIS, RB_CONFIG_PAL_BLUES, RB_CONFIG_PAL_DARK_MODE, RB_CONFIG_PAL_GOLD, RB_CONFIG_PAL_HEAVY_METAL,
	RB_CONFIG_PAL_JUNGLE, RB_CONFIG_PAL_LITHE_DARK, RB_CONFIG_PAL_PATTERNTEXT, RB_CONFIG_PAL_ROSE, RB_CONFIG_PAL_USER_DEFINED,
	RB_CONFIG_PAL_VIOLENT, RB_CONFIG_PAL_WHY_COLORS, RB_CONFIG_SCOPE_LINED, RB_CONFIG_SCOPE_NORMAL, RB_CONFIG_SMALLER_LATENCY,
	RB_CONFIG_WIN_SIZE_1X, RB_CONFIG_WIN_SIZE_2X, RB_CONFIG_WIN_SIZE_3X, RB_CONFIG_WIN_SIZE_4X, RB_CONFIG_WIN_SIZE_AUTO,
	RB_GROUP_CONFIG_AUDIO_BIT_DEPTH, RB_GROUP_CONFIG_AUDIO_FREQ, RB_GROUP_CONFIG_AUDIO_INPUT_FREQ, RB_GROUP_CONFIG_AUDIO_INTERPOLATION, RB_GROUP_CONFIG_FILESORT,
	RB_GROUP_CONFIG_FONT, RB_GROUP_CONFIG_FREQ_SLIDES, RB_GROUP_CONFIG_MOUSE, RB_GROUP_CONFIG_MOUSE_BUSY, RB_GROUP_CONFIG_PAL_ENTRIES,
	RB_GROUP_CONFIG_PAL_PRESET, RB_GROUP_CONFIG_PATTERN_CHANS, RB_GROUP_CONFIG_SCOPE, RB_GROUP_CONFIG_SELECT, RB_GROUP_CONFIG_SOUND_BUFF_SIZE,
	RB_GROUP_CONFIG_WIN_SIZE, REDRAW_SCREEN, RESTORE_SCREENS, SB_AMP_SCROLL, SB_AUDIO_INPUT_SCROLL,
	SB_AUDIO_OUTPUT_SCROLL, SB_MASTERVOL_SCROLL, SB_MIDI_INPUT_SCROLL, SB_MIDI_SENS, SB_PAL_B,
	SB_PAL_CONTRAST, SB_PAL_G, SB_PAL_R, TB_CONF_DEF_INSTRS_DIR, TB_CONF_DEF_MODS_DIR,
	TB_CONF_DEF_PATTS_DIR, TB_CONF_DEF_SAMPS_DIR, TB_CONF_DEF_TRACKS_DIR, UPDATE_RENDERER, CONFIG_FILE_SIZE,
	CONFIG_SCREEN_AUDIO, CONFIG_SCREEN_LAYOUT, CONFIG_SCREEN_MISCELLANEOUS, CONFIG_SCREEN_MIDI_INPUT, MAX_CHANS_SHOWN_4,
	MAX_CHANS_SHOWN_6, MAX_CHANS_SHOWN_8, MAX_CHANS_SHOWN_12, PATT_FONT_CAPITALS, PATT_FONT_LOWERCASE,
	PATT_FONT_FUTURE, PATT_FONT_BOLD, FILESORT_EXT, FILESORT_NAME, DONT_SHOW_IMPORT_WARNING_FLAG,
	DONT_SHOW_NOT_YET_APPLIED_WARNING_FLAG, NO_VOLRAMP_FLAG, BITDEPTH_16, BITDEPTH_32, BUFFSIZE_512,
	BUFFSIZE_1024, BUFFSIZE_2048, LINED_SCOPES, PRECISE_BPM, START_IN_FULLSCR,
	// ft2_diskop.rs
	CB_DISKOP_SHOW_ALL, PB_DISKOP_DELETE, PB_DISKOP_EXIT, PB_DISKOP_LIST_DOWN, PB_DISKOP_LIST_UP,
	PB_DISKOP_MAKEDIR, PB_DISKOP_PARENT, PB_DISKOP_REFRESH, PB_DISKOP_RENAME, PB_DISKOP_ROOT,
	PB_DISKOP_SAVE, PB_DISKOP_SET_PATH, RB_DISKOP_INS_SAVEAS_XI, RB_DISKOP_INSTR, RB_DISKOP_MOD_SAVEAS_MOD,
	RB_DISKOP_MOD_SAVEAS_WAV, RB_DISKOP_MOD_SAVEAS_XM, RB_DISKOP_MODULE, RB_DISKOP_PAT_SAVEAS_XP, RB_DISKOP_PATTERN,
	RB_DISKOP_SAMPLE, RB_DISKOP_SMP_SAVEAS_IFF, RB_DISKOP_SMP_SAVEAS_RAW, RB_DISKOP_SMP_SAVEAS_WAV, RB_DISKOP_TRACK,
	RB_DISKOP_TRK_SAVEAS_XT, RB_GROUP_DISKOP_INS_SAVEAS, RB_GROUP_DISKOP_ITEM, RB_GROUP_DISKOP_MOD_SAVEAS, RB_GROUP_DISKOP_PAT_SAVEAS,
	RB_GROUP_DISKOP_SMP_SAVEAS, RB_GROUP_DISKOP_TRK_SAVEAS, DISKOP_ITEM_MODULE, DISKOP_ITEM_INSTR, DISKOP_ITEM_SAMPLE,
	DISKOP_ITEM_PATTERN, DISKOP_ITEM_TRACK, MOD_SAVE_MODE_MOD, MOD_SAVE_MODE_XM, MOD_SAVE_MODE_WAV,
	SMP_SAVE_MODE_RAW, SMP_SAVE_MODE_IFF, SMP_SAVE_MODE_WAV, PAL_BLCKTXT, DISKOP_ENTRY_NUM,
	// ft2_wav_renderer.rs
	CB_WAV_RENDER_INDIVIDUAL_TRACKS, PB_WAV_AMP_DOWN, PB_WAV_AMP_UP, PB_WAV_END_DOWN, PB_WAV_END_UP,
	PB_WAV_EXIT, PB_WAV_FREQ_DOWN, PB_WAV_FREQ_UP, PB_WAV_RENDER, PB_WAV_START_DOWN,
	PB_WAV_START_UP, RB_GROUP_WAV_RENDER_BITDEPTH, RB_WAV_RENDER_BITDEPTH16, RB_WAV_RENDER_BITDEPTH32, MIN_WAV_RENDER_FREQ,
	MAX_WAV_RENDER_FREQ,
	// ft2_palette.rs
	PAL_PATTEXT, PAL_BLCKMRK, PAL_BLCKTXT, PAL_BUTTONS, PAL_MOUSEPT,
	PAL_LOOPPIN, PAL_TEXTMRK, PAL_BOXSLCT, PAL_ARCTIC, PAL_AURORA_BOREALIS,
	PAL_BLUES, PAL_GOLD, PAL_HEAVY_METAL, PAL_JUNGLE, PAL_LITHE_DARK,
	PAL_ROSE, PAL_DARK_MODE, PAL_VIOLENT, PAL_WHY_COLORS, PAL_USER_DEFINED,
	RB_CONFIG_PAL_BLOCKMARK, RB_CONFIG_PAL_TEXTONBLOCK, RB_CONFIG_PAL_MOUSE, RB_CONFIG_PAL_DESKTOP, RB_CONFIG_PAL_BUTTONS,
	// ft2_about.rs
	PB_EXIT_ABOUT,
	// ft2_help.rs
	PB_HELP_EXIT, PB_HELP_SCROLL_UP, PB_HELP_SCROLL_DOWN, RB_GROUP_HELP, RB_HELP_FEATURES,
	RB_HELP_EFFECTS, RB_HELP_KEYBINDINGS, RB_HELP_HOW_TO_USE_FT2, RB_HELP_FAQ, RB_HELP_KNOWN_BUGS,
	// ft2_nibbles.rs
	PB_NIBBLES_PLAY, PB_NIBBLES_HELP, PB_NIBBLES_HIGHS, PB_NIBBLES_EXIT, CB_NIBBLES_SURROUND,
	CB_NIBBLES_GRID, CB_NIBBLES_WRAP, RB_GROUP_NIBBLES_PLAYERS, RB_GROUP_NIBBLES_DIFFICULTY, RB_NIBBLES_1PLAYER,
	RB_NIBBLES_2PLAYERS, RB_NIBBLES_NOVICE, RB_NIBBLES_AVERAGE, RB_NIBBLES_PRO, RB_NIBBLES_TRITON,
	// ft2_midi.rs, ft2_sampling.rs
	MAX_MIDI_DEVICES, SAMPLE_AREA_WIDTH, SAMPLE_AREA_Y_CENTER,
	// ft2_trim.rs
	CB_TRIM_PATT, CB_TRIM_INST, CB_TRIM_SAMP, CB_TRIM_CHAN, CB_TRIM_SMPD, CB_TRIM_CONV, PB_TRIM_CALC, PB_TRIM_TRIM,
	// ft2_smpfx.rs
	CB_SAMPFX_NORMALIZATION, PB_SAMP_PNOTE_UP, PB_SAMP_PNOTE_DOWN, PB_SAMP_STOP, PB_SAMP_PWAVE, PB_SAMP_PRANGE, PB_SAMP_PDISPLAY, PB_SAMP_SHOW_RANGE, PB_SAMP_RANGE_ALL, PB_SAMP_CLR_RANGE, PB_SAMP_ZOOM_OUT, PB_SAMP_SHOW_ALL, PB_SAMP_SAVE_RNG, PB_SAMP_CUT, PB_SAMP_COPY, PB_SAMP_PASTE, PB_SAMP_CROP, PB_SAMP_VOLUME, PB_SAMP_EFFECTS, PB_SAMPFX_CYCLES_UP, PB_SAMPFX_CYCLES_DOWN, PB_SAMPFX_TRIANGLE, PB_SAMPFX_SAW, PB_SAMPFX_SINE, PB_SAMPFX_SQUARE, PB_SAMPFX_RESO_UP, PB_SAMPFX_RESO_DOWN, PB_SAMPFX_LOWPASS, PB_SAMPFX_HIGHPASS, PB_SAMPFX_SUB_BASS, PB_SAMPFX_SUB_TREBLE, PB_SAMPFX_ADD_BASS, PB_SAMPFX_ADD_TREBLE, PB_SAMPFX_SET_AMP, PB_SAMPFX_UNDO, PB_SAMPFX_XFADE, PB_SAMPFX_BACK,
	// ft2_inst_ed.rs
	SB_INST_VOL, SB_INST_PAN, SB_INST_FTUNE, SB_INST_FADEOUT, SB_INST_VIBSPEED, SB_INST_VIBDEPTH, SB_INST_VIBSWEEP, SB_INST_EXT_MIDI_CH, SB_INST_EXT_MIDI_PRG, SB_INST_EXT_MIDI_BEND, CB_INST_VENV, CB_INST_VENV_SUS, CB_INST_VENV_LOOP, CB_INST_PENV, CB_INST_PENV_SUS, CB_INST_PENV_LOOP, CB_INST_EXT_MIDI, CB_INST_EXT_MUTE, PB_INST_VDEF1, PB_INST_HALFTONE_DOWN, PB_INST_EXT_MIDI_CH_DOWN, PB_INST_EXT_MIDI_BEND_UP, RB_INST_WAVE_SINE, RB_INST_WAVE_SQUARE, RB_INST_WAVE_RAMP_DOWN, RB_INST_WAVE_RAMP_UP, RB_GROUP_INST_WAVEFORM,
	// ft2_sample_ed.rs
	PB_SAMP_SCROLL_LEFT, PB_SAMP_SCROLL_RIGHT, PB_SAMP_REPLEN_DOWN, PB_SAMP_EXIT, PB_SAMP_EXT_CLEAR_COPYBUF, PB_SAMP_EXT_MIX_SAMPLE, RB_SAMPLE_NO_LOOP, RB_SAMPLE_FORWARD_LOOP, RB_SAMPLE_PINGPONG_LOOP, RB_SAMPLE_8BIT, RB_SAMPLE_16BIT, RB_GROUP_SAMPLE_LOOP, RB_GROUP_SAMPLE_DEPTH, SMP_DAT_OFFSET, SAMPLE_PAD_LENGTH,
};
const size_t ft2_noteLayout[] =
{
	sizeof (note_t),
	offsetof(note_t, note),
	offsetof(note_t, instr),
	offsetof(note_t, vol),
	offsetof(note_t, efx),
	offsetof(note_t, efxData)
};

const size_t ft2_midiLayout[] =
{
	sizeof (midi_t),
	offsetof(midi_t, inputDeviceName),
	offsetof(midi_t, inputDeviceNames),
	offsetof(midi_t, initThreadDone),
	offsetof(midi_t, callbackBusy),
	offsetof(midi_t, enable),
	offsetof(midi_t, rescanDevicesFlag),
	offsetof(midi_t, inputDevice),
	offsetof(midi_t, numInputDevices),
	offsetof(midi_t, currMIDIVibDepth),
	offsetof(midi_t, currMIDIPitch),
	offsetof(midi_t, initMidiThread)
};

const size_t ft2_lastChInstrLayout[] =
{
	sizeof (lastChInstr_t),
	offsetof(lastChInstr_t, smpNum),
	offsetof(lastChInstr_t, instrNum)
};


const size_t ft2_bmpLayout[] =
{
	sizeof (bmp_t),
	offsetof(bmp_t, buttonGfx),
	offsetof(bmp_t, font1),
	offsetof(bmp_t, font2),
	offsetof(bmp_t, font3),
	offsetof(bmp_t, font4),
	offsetof(bmp_t, font6),
	offsetof(bmp_t, font7),
	offsetof(bmp_t, font8),
	offsetof(bmp_t, ft2LogoBadges),
	offsetof(bmp_t, ft2ByBadges),
	offsetof(bmp_t, radiobuttonGfx),
	offsetof(bmp_t, checkboxGfx),
	offsetof(bmp_t, midiLogo),
	offsetof(bmp_t, nibblesLogo),
	offsetof(bmp_t, nibblesStages),
	offsetof(bmp_t, loopPins),
	offsetof(bmp_t, mouseCursors),
	offsetof(bmp_t, mouseCursorBusyClock),
	offsetof(bmp_t, mouseCursorBusyGlass),
	offsetof(bmp_t, whitePianoKeys),
	offsetof(bmp_t, blackPianoKeys),
	offsetof(bmp_t, vibratoWaveforms),
	offsetof(bmp_t, scopeRec),
	offsetof(bmp_t, scopeMute),
	offsetof(bmp_t, ft2AboutLogo)
};


const size_t ft2_videoLayout[] =
{
	sizeof (video_t),
	offsetof(video_t, fullscreen),
	offsetof(video_t, showFPSCounter),
	offsetof(video_t, useCustomRenderRect),
	offsetof(video_t, vsync60HzPresent),
	offsetof(video_t, windowHidden),
	offsetof(video_t, windowModeUpscaleFactor),
	offsetof(video_t, renderX),
	offsetof(video_t, renderY),
	offsetof(video_t, renderW),
	offsetof(video_t, renderH),
	offsetof(video_t, displayW),
	offsetof(video_t, displayH),
	offsetof(video_t, windowW),
	offsetof(video_t, windowH),
	offsetof(video_t, mouseCursorUpscaleFactor),
	offsetof(video_t, frameBuffer),
	offsetof(video_t, palette),
	offsetof(video_t, dMonitorRefreshRate),
	offsetof(video_t, dDpiZoomFactorX),
	offsetof(video_t, dDpiZoomFactorY),
	offsetof(video_t, dMouseXMul),
	offsetof(video_t, dMouseYMul),
	offsetof(video_t, vblankHpc),
	offsetof(video_t, window),
	offsetof(video_t, renderRect),
	offsetof(video_t, renderer),
	offsetof(video_t, texture),
	offsetof(video_t, iconSurface)
};

const size_t ft2_mouseLayout[] =
{
	sizeof (mouse_t),
	offsetof(mouse_t, setPosFlag),
	offsetof(mouse_t, leftButtonPressed),
	offsetof(mouse_t, rightButtonPressed),
	offsetof(mouse_t, leftButtonReleased),
	offsetof(mouse_t, rightButtonReleased),
	offsetof(mouse_t, firstTimePressingButton),
	offsetof(mouse_t, mouseOverTextBox),
	offsetof(mouse_t, buttonCounter),
	offsetof(mouse_t, mode),
	offsetof(mouse_t, lastUsedObjectID),
	offsetof(mouse_t, lastUsedObjectType),
	offsetof(mouse_t, lastEditBox),
	offsetof(mouse_t, absX),
	offsetof(mouse_t, absY),
	offsetof(mouse_t, rawX),
	offsetof(mouse_t, rawY),
	offsetof(mouse_t, x),
	offsetof(mouse_t, y),
	offsetof(mouse_t, lastX),
	offsetof(mouse_t, lastY),
	offsetof(mouse_t, xBias),
	offsetof(mouse_t, yBias),
	offsetof(mouse_t, setPosX),
	offsetof(mouse_t, setPosY),
	offsetof(mouse_t, buttonState)
};

const size_t ft2_sdlRectLayout[] =
{
	sizeof (SDL_Rect),
	offsetof(SDL_Rect, x),
	offsetof(SDL_Rect, y),
	offsetof(SDL_Rect, w),
	offsetof(SDL_Rect, h)
};

const size_t ft2_sdlDisplayModeLayout[] =
{
	sizeof (SDL_DisplayMode),
	offsetof(SDL_DisplayMode, format),
	offsetof(SDL_DisplayMode, w),
	offsetof(SDL_DisplayMode, h),
	offsetof(SDL_DisplayMode, refresh_rate),
	offsetof(SDL_DisplayMode, driverdata)
};
#ifdef _WIN32
const size_t ft2_videoHWndOffset = offsetof(video_t, hWnd);
#endif

const size_t ft2_textBoxLayout[] =
{
	sizeof (textBox_t),
	offsetof(textBox_t, x),
	offsetof(textBox_t, y),
	offsetof(textBox_t, w),
	offsetof(textBox_t, h),
	offsetof(textBox_t, tx),
	offsetof(textBox_t, ty),
	offsetof(textBox_t, maxChars),
	offsetof(textBox_t, rightMouseButton),
	offsetof(textBox_t, changeMouseCursor),
	offsetof(textBox_t, textPtr),
	offsetof(textBox_t, visible),
	offsetof(textBox_t, renderBuf),
	offsetof(textBox_t, cursorPos),
	offsetof(textBox_t, renderW),
	offsetof(textBox_t, renderBufW),
	offsetof(textBox_t, renderBufH),
	offsetof(textBox_t, bufOffset)
};

// only the leading fields of SDL_Surface are mirrored (no sizeof)
const size_t ft2_sdlSurfaceHeadLayout[] =
{
	0,
	offsetof(SDL_Surface, flags),
	offsetof(SDL_Surface, format),
	offsetof(SDL_Surface, w),
	offsetof(SDL_Surface, h),
	offsetof(SDL_Surface, pitch),
	offsetof(SDL_Surface, pixels)
};

const size_t ft2_checkBoxLayout[] =
{
	sizeof (checkBox_t),
	offsetof(checkBox_t, x),
	offsetof(checkBox_t, y),
	offsetof(checkBox_t, clickAreaWidth),
	offsetof(checkBox_t, clickAreaHeight),
	offsetof(checkBox_t, callbackFunc),
	offsetof(checkBox_t, state),
	offsetof(checkBox_t, checked),
	offsetof(checkBox_t, visible)
};

const size_t ft2_radioButtonLayout[] =
{
	sizeof (radioButton_t),
	offsetof(radioButton_t, x),
	offsetof(radioButton_t, y),
	offsetof(radioButton_t, clickAreaWidth),
	offsetof(radioButton_t, group),
	offsetof(radioButton_t, callbackFunc),
	offsetof(radioButton_t, state),
	offsetof(radioButton_t, visible)
};

const size_t ft2_pushButtonLayout[] =
{
	sizeof (pushButton_t),
	offsetof(pushButton_t, x),
	offsetof(pushButton_t, y),
	offsetof(pushButton_t, w),
	offsetof(pushButton_t, h),
	offsetof(pushButton_t, preDelay),
	offsetof(pushButton_t, delayFrames),
	offsetof(pushButton_t, caption),
	offsetof(pushButton_t, caption2),
	offsetof(pushButton_t, callbackFuncOnDown),
	offsetof(pushButton_t, callbackFuncOnUp),
	offsetof(pushButton_t, state),
	offsetof(pushButton_t, bitmapFlag),
	offsetof(pushButton_t, visible),
	offsetof(pushButton_t, bitmapUnpressed),
	offsetof(pushButton_t, bitmapPressed)
};

const size_t ft2_scrollBarLayout[] =
{
	sizeof (scrollBar_t),
	offsetof(scrollBar_t, x),
	offsetof(scrollBar_t, y),
	offsetof(scrollBar_t, w),
	offsetof(scrollBar_t, h),
	offsetof(scrollBar_t, type),
	offsetof(scrollBar_t, thumbType),
	offsetof(scrollBar_t, callbackFunc),
	offsetof(scrollBar_t, visible),
	offsetof(scrollBar_t, state),
	offsetof(scrollBar_t, pos),
	offsetof(scrollBar_t, page),
	offsetof(scrollBar_t, end),
	offsetof(scrollBar_t, thumbX),
	offsetof(scrollBar_t, thumbY),
	offsetof(scrollBar_t, thumbW),
	offsetof(scrollBar_t, thumbH),
	offsetof(scrollBar_t, originalThumbSize)
};

const size_t ft2_keybLayout[] =
{
	sizeof (keyb_t),
	offsetof(keyb_t, keyRepeat),
	offsetof(keyb_t, keyPressed),
	offsetof(keyb_t, ignoreCurrKeyUp),
	offsetof(keyb_t, ignoreTextEditKey),
	offsetof(keyb_t, ignoreNoteEnterKey),
	offsetof(keyb_t, numPadPlusPressed),
	offsetof(keyb_t, keyModifierDown),
	offsetof(keyb_t, leftCommandPressed),
	offsetof(keyb_t, leftWinKeyDown),
	offsetof(keyb_t, leftShiftPressed),
	offsetof(keyb_t, leftCtrlPressed),
	offsetof(keyb_t, leftAltPressed)
};

const size_t ft2_okBoxDataLayout[] =
{
	sizeof (okBoxData_t),
	offsetof(okBoxData_t, active),
	offsetof(okBoxData_t, type),
	offsetof(okBoxData_t, returnData),
	offsetof(okBoxData_t, headline),
	offsetof(okBoxData_t, text),
	offsetof(okBoxData_t, checkBoxCallback)
};

const size_t ft2_pal16Layout[] =
{
	sizeof (pal16),
	offsetof(pal16, r),
	offsetof(pal16, g),
	offsetof(pal16, b)
};

const size_t ft2_highScoreTypeLayout[] =
{
	sizeof (highScoreType),
	offsetof(highScoreType, nameLen),
	offsetof(highScoreType, name),
	offsetof(highScoreType, score),
	offsetof(highScoreType, level)
};

const size_t ft2_configLayout[] =
{
	sizeof (config_t),
	offsetof(config_t, cfgID),
	offsetof(config_t, version),
	offsetof(config_t, audioFreq),
	offsetof(config_t, utEnhet),
	offsetof(config_t, masterVol),
	offsetof(config_t, inputVol),
	offsetof(config_t, inputDev),
	offsetof(config_t, interpolation),
	offsetof(config_t, internMode),
	offsetof(config_t, stereoMode),
	offsetof(config_t, specialFlags2),
	offsetof(config_t, dontShowAgainFlags),
	offsetof(config_t, inEnhet),
	offsetof(config_t, sbPort),
	offsetof(config_t, sbDMA),
	offsetof(config_t, sbHiDMA),
	offsetof(config_t, sbInt),
	offsetof(config_t, sbOutFilter),
	offsetof(config_t, true16Bit),
	offsetof(config_t, ptnStretch),
	offsetof(config_t, ptnHex),
	offsetof(config_t, ptnInstrZero),
	offsetof(config_t, ptnFrmWrk),
	offsetof(config_t, ptnLineLight),
	offsetof(config_t, ptnShowVolColumn),
	offsetof(config_t, ptnChnNumbers),
	offsetof(config_t, ptnLineLightStep),
	offsetof(config_t, ptnFont),
	offsetof(config_t, ptnAcc),
	offsetof(config_t, userPal),
	offsetof(config_t, comMacro),
	offsetof(config_t, volMacro),
	offsetof(config_t, multiRec),
	offsetof(config_t, multiKeyJazz),
	offsetof(config_t, multiEdit),
	offsetof(config_t, multiRecChn),
	offsetof(config_t, recRelease),
	offsetof(config_t, recQuant),
	offsetof(config_t, recQuantRes),
	offsetof(config_t, recTrueInsert),
	offsetof(config_t, recMIDIChn),
	offsetof(config_t, recMIDIAllChn),
	offsetof(config_t, recMIDITransp),
	offsetof(config_t, recMIDITranspVal),
	offsetof(config_t, recMIDIVelocity),
	offsetof(config_t, recMIDIAftert),
	offsetof(config_t, recMIDIVolSens),
	offsetof(config_t, ptnAlternativeLayout),
	offsetof(config_t, smpCutToBuffer),
	offsetof(config_t, ptnCutToBuffer),
	offsetof(config_t, killNotesOnStopPlay),
	offsetof(config_t, specialFlags),
	offsetof(config_t, windowFlags),
	offsetof(config_t, modulesPathLen),
	offsetof(config_t, modulesPath),
	offsetof(config_t, instrPathLen),
	offsetof(config_t, instrPath),
	offsetof(config_t, samplesPathLen),
	offsetof(config_t, samplesPath),
	offsetof(config_t, patternsPathLen),
	offsetof(config_t, patternsPath),
	offsetof(config_t, tracksPathLen),
	offsetof(config_t, tracksPath),
	offsetof(config_t, id_FastLogo),
	offsetof(config_t, id_TritonProd),
	offsetof(config_t, cfg_StdPalNum),
	offsetof(config_t, cfg_AutoSave),
	offsetof(config_t, smpEd_SampleNote),
	offsetof(config_t, NI_HighScore),
	offsetof(config_t, NI_NumPlayers),
	offsetof(config_t, NI_Speed),
	offsetof(config_t, NI_Surround),
	offsetof(config_t, NI_Grid),
	offsetof(config_t, NI_Wrap),
	offsetof(config_t, NI_HighScoreChecksum),
	offsetof(config_t, mouseType),
	offsetof(config_t, mouseAnimType),
	offsetof(config_t, mouseSpeed),
	offsetof(config_t, keyLayout),
	offsetof(config_t, boostLevel),
	offsetof(config_t, stdEnvPoints),
	offsetof(config_t, stdVolEnvLength),
	offsetof(config_t, stdVolEnvSustain),
	offsetof(config_t, stdVolEnvLoopStart),
	offsetof(config_t, stdVolEnvLoopEnd),
	offsetof(config_t, stdPanEnvLength),
	offsetof(config_t, stdPanEnvSustain),
	offsetof(config_t, stdPanEnvLoopStart),
	offsetof(config_t, stdPanEnvLoopEnd),
	offsetof(config_t, stdFadeout),
	offsetof(config_t, stdVibRate),
	offsetof(config_t, stdVibDepth),
	offsetof(config_t, stdVibSweep),
	offsetof(config_t, stdVibType),
	offsetof(config_t, stdVolEnvFlags),
	offsetof(config_t, stdPanEnvFlags),
	offsetof(config_t, antStars),
	offsetof(config_t, ptnMaxChannels),
	offsetof(config_t, sampleRates),
	offsetof(config_t, cfg_OverwriteWarning),
	offsetof(config_t, cfg_SortPriority),
	offsetof(config_t, cfg_DPMIMemLimit),
	offsetof(config_t, cfg_DPMIMemLimitEnabled),
	offsetof(config_t, audioInputFreq)
};

