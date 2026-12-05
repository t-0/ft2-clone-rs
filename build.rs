// The program is all Rust: this finds SDL2 (and links it), compiles the
// Windows resources, and, for the differential tests only (FT2_REF_DIR), the
// pre-port reference C plus the test-only C in src/ (the struct layout check
// and the test shim).

use std::path::{Path, PathBuf};

fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();

    let sdl = find_sdl2(&target_os);
    // (the SDL2 version the program is built against: ft2_main.rs checks it at startup)
    println!("cargo:rustc-env=FT2_SDL_VERSION={}", sdl.version);

    build_c_reference(&sdl);

    // the build date in C's __DATE__ format ("Nov 28 2026"), for the about screen
    println!("cargo:rustc-env=FT2_BUILD_DATE={}", build_date());

    if target_os == "macos" {
        for fw in ["Cocoa", "CoreAudio", "CoreFoundation"] {
            println!("cargo:rustc-link-lib=framework={fw}");
        }
    } else if target_os == "linux" {
        if pkg_config::probe_library("libfts").is_err() {
            // glibc provides fts; musl needs musl-fts
        }
    } else if target_os == "windows" {
        for lib in ["shlwapi", "winmm", "ole32", "shell32", "user32", "gdi32"] {
            println!("cargo:rustc-link-lib={lib}");
        }
        windows_resources();
    }
}

/// Windows: compiles src/ft2-clone.rc (version info, icon, manifest) into the
/// program, with zig's or MinGW's resource compiler for the GNU targets (e.g.
/// cross-compiling with cargo-zigbuild) or rc.exe (via embed-resource) for
/// MSVC. Without a resource compiler the program builds without them.
fn windows_resources() {
    for f in ["src/ft2-clone.rc", "src/ft2-clone.manifest", "src/gfxdata/icon/ft2-clone.ico"] {
        println!("cargo:rerun-if-changed={f}");
    }
    // the version ("2.30"; the same as ft2_video.rs's PROG_VER_STR)
    let ver = format!(
        "{}.{}",
        std::env::var("CARGO_PKG_VERSION_MAJOR").unwrap(),
        std::env::var("CARGO_PKG_VERSION_MINOR").unwrap()
    );
    let wide = std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap() == "64";
    let mut defines = vec![format!("PROG_VER_STR=\"{ver}\"")];
    if wide {
        defines.push("_WIN64".into());
    }

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        #[cfg(windows)]
        {
            embed_resource::compile("src/ft2-clone.rc", &defines).manifest_required().unwrap();
            return;
        }
        #[cfg(not(windows))]
        {
            println!("cargo:warning=no Windows resources (icon, version, manifest): MSVC builds need Windows");
            return;
        }
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("ft2-clone-res.o");
    let _ = std::fs::remove_file(&out);
    let run = |cmd: &mut std::process::Command| cmd.current_dir("src").status().is_ok_and(|s| s.success());
    let zig = std::env::var("ZIG").unwrap_or_else(|_| "zig".into());
    let mut zig_cmd = std::process::Command::new(&zig);
    zig_cmd.args(["rc", "/:auto-includes", "gnu", "/:target", if wide { "x64" } else { "x86" }]);
    for d in &defines {
        zig_cmd.arg("/d").arg(d);
    }
    if !wide {
        // (zig's preprocessor defines it whatever the target)
        zig_cmd.args(["/u", "_WIN64"]);
    }
    zig_cmd.arg("/fo").arg(&out).arg("ft2-clone.rc");
    let ok = run(&mut zig_cmd)
        || ["x86_64-w64-mingw32-windres", "i686-w64-mingw32-windres", "windres"].iter().any(|w| {
            let mut c = std::process::Command::new(w);
            c.args(["-O", "coff", "-F", if wide { "pe-x86-64" } else { "pe-i386" }]);
            for d in &defines {
                c.arg(format!("-D{d}"));
            }
            run(c.arg("-i").arg("ft2-clone.rc").arg("-o").arg(&out))
        });
    if ok {
        println!("cargo:rustc-link-arg-bins={}", out.display());
    } else {
        println!("cargo:warning=no Windows resources (icon, version, manifest): no zig or windres found");
    }
}

/// Optional: compile pre-port copies of C files with their exported symbols
/// renamed to `ref_*`, for differential tests against the Rust ports.
///
/// Set FT2_REF_DIR to a directory holding the old files (see PORTING.md).
/// For each group below whose files are all present, the group is compiled
/// and `cfg(ft2_ref_<name>)` is set, enabling that group's tests.
fn build_c_reference(sdl: &Sdl2) {
    struct RefGroup {
        name: &'static str,
        files: &'static [&'static str],
        /// symbols to rename to ref_<symbol> ("name=replacement" for anything else)
        symbols: &'static [&'static str],
        /// if non-empty: compile the files as one translation unit with this
        /// C code appended (test hooks that can reach the files' statics)
        hooks: &'static str,
    }
    const GROUPS: &[RefGroup] = &[
        RefGroup {
            name: "mix",
            files: &["ft2_mix.c", "ft2_windowed_sinc.c"], // + ft2_mix_macros.h
            symbols: &["mixFuncTab", "setupWindowedSincTables", "freeWindowedSincTables", "setWindowedSincIntrpTable"],
            hooks: "",
        },
        RefGroup {
            name: "audio",
            files: &["ft2_audio.c"],
            symbols: &[
                "audio", "pattSyncEntry", "chSyncEntry", "chSync", "pattSync", "pattQueueClearing", "chQueueClearing",
                "stopVoice", "setNewAudioSettings", "setAudioAmp", "decreaseMasterVol", "increaseMasterVol",
                "setNewAudioFreq", "setBackOldAudioFreq", "setMixerBPM", "audioSetVolRamp", "audioSetInterpolationType",
                "calcPanningTable", "resetRampVolumes", "updateVoices", "resetAudioDither", "mixReplayerTickToBuffer",
                "pattQueueReadSize", "pattQueueWriteSize", "pattQueuePush", "pattQueuePop", "pattQueuePeek",
                "getPattQueueTimestamp", "chQueueReadSize", "chQueueWriteSize", "chQueuePush", "chQueuePop",
                "chQueuePeek", "getChQueueTimestamp", "lockAudio", "unlockAudio", "resetSyncQueues",
                "lockMixerCallback", "unlockMixerCallback", "pauseAudio", "resumeAudio", "setupAudio", "closeAudio",
            ],
            hooks: "",
        },
        RefGroup {
            name: "replayer",
            files: &["ft2_replayer.c"],
            symbols: &[
                "playMode", "songPlaying", "audioPaused", "musicPaused", "replayerBusy", "note2PeriodLUT",
                "patternNumRows", "channel", "song", "instr", "pattern", "allocateInstr", "patternEmpty",
                "setupReplayer", "getRealUsedSamples", "getUsedSamples", "getPianoKey", "getSampleC4Hz",
                "period2ScopeDelta", "period2ScopeDrawDelta", "period2VoiceDelta", "pbPlayPtn", "pbPlaySong",
                "pbRecPtn", "pbRecSng", "calcMiscReplayerVars", "calcReplayerVars", "closeReplayer",
                "conv16BitSample", "conv8BitSample", "decCurIns", "decCurSmp", "decSongPos", "delta2Samp",
                "fixInstrAndSampleNames", "fixSongName", "fixString", "freeAllInstr", "freeAllPatterns", "freeInstr",
                "freeSample", "incCurIns", "incCurSmp", "incSongPos", "keyOff", "pauseMusic", "playRange",
                "playSample", "playTone", "removeSongModifiedFlag", "resetChannels", "resetMusic",
                "resetReplayerState", "resetVolumes", "resumeMusic", "samp2Delta", "setLinearPeriods",
                "setNewSongPos", "setNoEnvelope", "setPatternLen", "setSampleC4Hz", "setSongModifiedFlag",
                "setSongPos", "setStdEnvelope", "setSyncedReplayerVars", "startPlaying", "stopPlaying", "stopVoices",
                "tickReplayer", "triggerInstrument", "triggerNote", "updateChanNums", "updateVolPanAutoVib",
            ],
            hooks: "",
        },
        RefGroup {
            // module + sample loaders, including their C drivers (which own
            // the loaders' temporary globals); old copies are flat in FT2_REF_DIR
            name: "loaders",
            files: &[
                "ft2_module_loader.c", "ft2_load_xm.c", "ft2_load_s3m.c", "ft2_load_mod.c", "ft2_load_stk.c",
                "ft2_load_stm.c", "ft2_load_digi.c", "ft2_load_bem.c", "ft2_load_it.c", "ft2_sample_loader.c",
                "ft2_load_wav.c", "ft2_load_aiff.c", "ft2_load_iff.c", "ft2_load_brr.c", "ft2_load_raw.c",
                "ft2_load_compressed.c",
            ],
            symbols: &[
                "allocateTmpInstr", "allocateTmpPatt", "clearUnusedChannels", "detectBEM", "loadBEM", "loadDIGI",
                "loadIT", "loadMOD", "loadS3M", "loadSTK", "loadSTM", "loadXM", "handleLoadMusicEvents",
                "handleModuleLoadFromArg", "loadDroppedFile", "loadMusic", "instrTmp", "patternNumRowsTmp",
                "patternTmp", "songTmp", "supportedModExtensions", "tmpBuffer", "tmpLinearPeriodsFlag",
                "tmpPatternEmpty", "detectBRR", "detectFLAC", "detectMP3", "detectOGG", "loadAIFF", "loadBRR",
                "loadFLAC", "loadIFF", "loadMP3", "loadOGG", "loadRAW", "loadWAV", "loadSample", "loadAsInstrFlag",
                "normalize32BitFloatToSigned16Bit", "normalize64BitFloatToSigned16Bit", "normalizeSigned32Bit",
                "removeSampleIsLoadingFlag", "sampleSlot", "smpFilename", "smpFilenameSet", "supportedSmpExtensions",
                "tmpSmp",
            ],
            hooks: "",
        },
        RefGroup {
            name: "scopes",
            files: &["ft2_scopes.c", "ft2_scopedraw.c"], // + old ft2_scopes.h, ft2_scopedraw.h, ft2_scope_macros.h
            symbols: &[
                "getSamplePositionFromScopes", "stopAllScopes", "refreshScopes", "testScopesMouseDown", "drawScopes",
                "drawScopeFramework", "initScopes", "handleScopesFromChQueue", "lastChInstr", "scopeDrawRoutineTable",
            ],
            hooks: r#"
// test hooks into the original scopes' statics
void ref_updateScopesHook(void) { updateScopes(); }
volatile scope_t *ref_scopeArray(void) { return scope; }
"#,
        },
        RefGroup {
            name: "savers",
            files: &["ft2_module_saver.c", "ft2_sample_saver.c"],
            symbols: &["saveMusic", "saveXM", "saveSample", "okBoxThreadSafe"],
            // (okBoxThreadSafe is renamed too: the hook records messages instead
            // of waiting for the GUI thread)
            hooks: r#"
int16_t ft2_testLoaderSysReq(int16_t type, const char *headline, const char *text, void (*cb)(void));
int16_t okBoxThreadSafe(int16_t type, const char *headline, const char *text, void (*cb)(void))
{
	return ft2_testLoaderSysReq(type, headline, text, cb);
}
bool ref_saveMODHook(UNICHAR *filenameU) { return saveMOD(filenameU); }
bool ref_saveSampleNowHook(UNICHAR *filenameU, bool ranged)
{
	saveRangeFlag = ranged;
	switch (editor.sampleSaveMode)
	{
		case SMP_SAVE_MODE_RAW: return saveRawSample(filenameU, ranged);
		case SMP_SAVE_MODE_IFF: return saveIFFSample(filenameU, ranged);
		default: return saveWAVSample(filenameU, ranged);
	}
}
"#,
        },
        RefGroup {
            name: "config",
            files: &["ft2_config.c"],
            symbols: &[
                // the original works on the real (Rust-owned) config through a pointer the
                // test sets: `config_t config;` becomes `config_t (*ref_configPtr);`
                "config=(*ref_configPtr)",
                "resetConfig", "loadConfig", "loadConfig2", "saveConfig", "saveConfig2", "loadConfigOrSetDefaults",
                "showConfigScreen", "hideConfigScreen", "exitConfigScreen", "setConfigAudioRadioButtonStates",
                "configToggleImportWarning", "configToggleNotYetAppliedWarning", "configAmpDown", "configAmpUp",
                "configMasterVolDown", "configMasterVolUp", "configQuantizeUp", "configQuantizeDown", "configMIDIChnUp",
                "configMIDIChnDown", "configMIDITransUp", "configMIDITransDown", "configMIDISensDown",
                "configMIDISensUp", "rbConfigAudio", "rbConfigLayout", "rbConfigMiscellaneous", "rbConfigMidiInput",
                "rbConfigAudioShorterLatency", "rbConfigAudioMediumLatency", "rbConfigAudioBiggerLatency",
                "rbConfigAudio16Bit", "rbConfigAudio32BitFloat", "rbConfigAudioIntrpDisabled",
                "rbConfigAudioIntrpLinear", "rbConfigAudioIntrpQuadratic", "rbConfigAudioIntrpCubic",
                "rbConfigAudioIntrpSinc8", "rbConfigAudioIntrpSinc16", "rbConfigAudio44kHz", "rbConfigAudio48kHz",
                "rbConfigAudio96kHz", "rbConfigAudioInput44kHz", "rbConfigAudioInput48kHz", "rbConfigAudioInput96kHz",
                "rbConfigFreqSlidesAmiga", "rbConfigFreqSlidesLinear", "rbConfigMouseNice", "rbConfigMouseUgly",
                "rbConfigMouseAwful", "rbConfigMouseUsable", "rbConfigScopeStandard", "rbConfigMouseBusyVogue",
                "rbConfigMouseBusyMrH", "rbConfigScopeLined", "rbConfigPatt4Chans", "rbConfigPatt6Chans",
                "rbConfigPatt8Chans", "rbConfigPatt12Chans", "rbConfigFontCapitals", "rbConfigFontLowerCase",
                "rbConfigFontFuture", "rbConfigFontBold", "rbFileSortExt", "rbFileSortName", "rbWinSizeAuto",
                "rbWinSize1x", "rbWinSize2x", "rbWinSize3x", "rbWinSize4x", "cbToggleAutoSaveConfig",
                "cbMorePreciseBPM", "cbConfigVolRamp", "cbConfigPattStretch", "cbConfigHexCount",
                "cbConfigAccidential", "cbConfigShowZeroes", "cbConfigFramework", "cbConfigLineColors",
                "cbConfigChanNums", "cbConfigShowVolCol", "cbEnableCustomPointer", "cbSoftwareMouse",
                "cbSampCutToBuff", "cbPattCutToBuff", "cbKillNotesAtStop", "cbFileOverwriteWarn", "cbMultiChanRec",
                "cbMultiChanKeyJazz", "cbMultiChanEdit", "cbRecKeyOff", "cbQuantization", "cbChangePattLenInsDel",
                "cbAltPatternLayout", "cbMIDIEnable", "cbMIDIRecTransp", "cbMIDIRecAllChn", "cbMIDIRecVelocity",
                "cbMIDIRecAftert", "cbVsyncOff", "cbFullScreen", "cbPixelFilter", "cbStretchImage", "sbAmp",
                "sbMasterVol", "sbMIDISens",
            ],
            hooks: r#"
// test hook: load from a buffer (instead of FT2.CFG)
void ref_loadConfigFromBufferHook(const uint8_t *buf, bool defaults)
{
	memcpy(configBuffer, buf, CONFIG_FILE_SIZE);
	loadConfigFromBuffer(defaults);
}
"#,
        },
        RefGroup {
            name: "sysreqs",
            files: &["ft2_sysreqs.c"],
            symbols: &[
                "okBoxData", "loaderMsgBox", "loaderSysReq", "myLoaderMsgBoxThreadSafe", "myLoaderMsgBox", "okBox",
                "inputBox", "okBoxThreadSafe", "askUnsavedChanges", "quitBox",
                // the test feeds the dialogs' events itself (see sysreq_ref_tests.rs)
                "SDL_PollEvent",
            ],
            hooks: "",
        },
        RefGroup {
            name: "textboxes",
            files: &["ft2_textboxes.c"],
            symbols: &[
                "textBoxes", "textIsMarked", "exitTextEditing", "getTextCursorX", "getTextCursorY", "drawTextBox",
                "showTextBox", "hideTextBox", "handleTextBoxWhileMouseDown", "testTextBoxMouseDown",
                "updateTextBoxPointers", "setupInitialTextBoxPointers", "setTextCursorToEnd",
                "handleTextEditControl", "handleTextEditInputChar", "freeTextBoxes",
            ],
            hooks: r#"
// test hooks into the original's statics
void ref_getTextBoxStatics(int32_t *out)
{
	out[0] = markX1; out[1] = markX2; out[2] = oldCursorPos; out[3] = oldMouseX;
}
"#,
        },
        RefGroup {
            name: "widgets",
            files: &["ft2_checkboxes.c", "ft2_radiobuttons.c", "ft2_pushbuttons.c", "ft2_scrollbars.c"],
            symbols: &[
                "checkBoxes", "drawCheckBox", "showCheckBox", "hideCheckBox", "handleCheckBoxesWhileMouseDown",
                "testCheckBoxMouseDown", "testCheckBoxMouseRelease",
                "radioButtons", "drawRadioButton", "showRadioButton", "hideRadioButton", "checkRadioButton",
                "uncheckRadioButtonGroup", "showRadioButtonGroup", "hideRadioButtonGroup",
                "handleRadioButtonsWhileMouseDown", "testRadioButtonMouseDown", "testRadioButtonMouseRelease",
                "pushButtons", "drawPushButton", "showPushButton", "hidePushButton", "handlePushButtonsWhileMouseDown",
                "testPushButtonMouseDown", "testPushButtonMouseRelease",
                "scrollBars", "drawScrollBar", "showScrollBar", "hideScrollBar", "scrollBarScrollUp",
                "scrollBarScrollDown", "scrollBarScrollLeft", "scrollBarScrollRight", "setScrollBarPos",
                "getScrollBarPos", "setScrollBarEnd", "setScrollBarPageLength", "testScrollBarMouseDown",
                "testScrollBarMouseRelease", "handleScrollBarsWhileMouseDown", "initializeScrollBars",
            ],
            hooks: r#"
// test hooks into the originals' statics
void ref_getWidgetStatics(int64_t *out)
{
	out[0] = tmpCounter; out[1] = lastMouseX; out[2] = lastMouseY; out[3] = scrollBias;
}
"#,
        },
        RefGroup {
            name: "mouse",
            files: &["ft2_mouse.c"],
            symbols: &[
                "mouse", "armMacGhostMouseCursorFix", "freeMouseCursors", "createMouseCursors", "setMousePosToCenter",
                "animateBusyMouse", "setMouseShape", "setMouseMode", "resetMouseBusyAnimation", "setMouseBusy",
                "mouseAnimOn", "mouseAnimOff", "mouseWheelHandler", "mouseButtonUpHandler", "mouseButtonDownHandler",
                "handleLastGUIObjectDown", "updateMouseScaling", "readMouseXY",
            ],
            hooks: r#"
// test hooks into the original's statics
void ref_changeCursorIfOverTextBoxesHook(void) { changeCursorIfOverTextBoxes(); }
void ref_getMouseStatics(int32_t *out)
{
	out[0] = mouseBusyGfxBackwards; out[1] = mouseShape; out[2] = mouseModeGfxOffs; out[3] = mouseBusyGfxFrame;
}
"#,
        },
        RefGroup {
            name: "video",
            files: &["ft2_video.c"],
            symbols: &[
                "video", "resetFPSCounter", "beginFPSCounter", "endFPSCounter", "flipFrame", "showErrorMsgBox",
                "updateWindowTitle", "setupWindow", "setupRenderer", "closeVideo", "setLeftLoopPinState",
                "setRightLoopPinState", "getSpritePosX", "eraseSprites", "renderLoopPins", "renderSprites",
                "setupSprites", "freeSprites", "setSpritePos", "changeSpriteData", "hideSprite", "handleRedrawing",
                "enterFullscreen", "leaveFullscreen", "setWindowSizeFromConfig", "recreateTexture", "toggleFullscreen",
            ],
            hooks: r#"
// test hooks into the original's statics
void ref_drawFPSCounterHook(void) { drawFPSCounter(); }
void ref_setFPSState(double frameDurationDiv, uint64_t frameDuration)
{
	dFrameDurationDiv = frameDurationDiv;
	runningFrameDuration = frameDuration;
}
int32_t ref_getSpritePosY(int32_t i) { return sprites[i].y; }
"#,
        },
        RefGroup {
            name: "diskop",
            files: &["ft2_diskop.c"],
            symbols: &[
                "setupExecutablePath", "getFileSize", "getDiskOpItem", "updateCurrSongFilename",
                "getCurrSongFilename", "getDiskOpFilename", "getDiskOpCurPath", "getDiskOpModPath",
                "getDiskOpSmpPath", "changeFilenameExt", "diskOpChangeFilenameExt", "freeDiskOp", "setupDiskOp",
                "resetDiskOpModuleFilename", "diskOpSetFilename", "sanitizeFilename", "diskOpGoParent",
                "pbDiskOpRoot", "getExtOffset", "testDiskOpMouseDown", "testDiskOpMouseRelease",
                "diskOp_StartDirReadThread", "diskOp_DrawFilelist", "diskOp_DrawDirectory", "showDiskOpScreen",
                "hideDiskOpScreen", "exitDiskOpScreen", "toggleDiskOpScreen", "sbDiskOpSetPos", "pbDiskOpListUp",
                "pbDiskOpListDown", "pbDiskOpParent", "cbDiskOpAllFiles", "pbDiskOpSave", "pbDiskOpDelete",
                "pbDiskOpRename", "pbDiskOpMakeDir", "pbDiskOpRefresh", "pbDiskOpSetPath", "pbDiskOpExit",
                "rbDiskOpModule", "rbDiskOpInstr", "rbDiskOpSample", "rbDiskOpPattern", "rbDiskOpTrack",
                "rbDiskOpModSaveXm", "rbDiskOpModSaveMod", "rbDiskOpModSaveWav", "rbDiskOpSmpSaveWav",
                "rbDiskOpSmpSaveRaw", "rbDiskOpSmpSaveIff", "trimEntryName", "createFileOverwriteText",
                "fileExistsAnsi",
            ],
            hooks: r#"
// test hook: the original's statics as text (same format as ft2_diskop.rs's test_dump())
static int whichName(const char *p)
{
	const char *n[5] = { modTmpFName, insTmpFName, smpTmpFName, patTmpFName, trkTmpFName };
	for (int i = 0; i < 5; i++) if (p == n[i]) return i;
	return -1;
}
static int whichPath(const UNICHAR *p)
{
	const UNICHAR *n[5] = { FReq_ModCurPathU, FReq_InsCurPathU, FReq_SmpCurPathU, FReq_PatCurPathU, FReq_TrkCurPathU };
	for (int i = 0; i < 5; i++) if (p == n[i]) return i;
	return -1;
}
static char dumpBuf[1 << 20];
const char *ref_diskOpDump(void)
{
	char *d = dumpBuf, *e = dumpBuf + sizeof (dumpBuf);
	d += snprintf(d, e-d, "item=%d all=%d set=%d%d%d%d first=%d sel=%d count=%d pos=%d lastY=%d file=%d cur=%d\n",
		FReq_Item, FReq_ShowAllFiles, insPathSet, smpPathSet, patPathSet, trkPathSet, firstTimeOpeningDiskOp,
		FReq_EntrySelected, FReq_FileCount, FReq_DirPos, lastMouseY, whichName(FReq_FileName), whichPath(FReq_CurPathU));
	d += snprintf(d, e-d, "names=%s|%s|%s|%s|%s\n", modTmpFName, insTmpFName, smpTmpFName, patTmpFName, trkTmpFName);
	d += snprintf(d, e-d, "utf8=%s\nsysreq=%s\nnametemp=%s\n", modTmpFNameUTF8 ? modTmpFNameUTF8 : "(null)", FReq_SysReqText, FReq_NameTemp);
	d += snprintf(d, e-d, "paths=%s|%s|%s|%s|%s\n", FReq_ModCurPathU, FReq_InsCurPathU, FReq_SmpCurPathU, FReq_PatCurPathU, FReq_TrkCurPathU);
	for (int32_t i = 0; i < FReq_FileCount && d < e - 1; i++)
		d += snprintf(d, e-d, "%s %d %d\n", FReq_Buffer[i].nameU, FReq_Buffer[i].isDir, FReq_Buffer[i].filesize);
	return dumpBuf;
}
void ref_diskOpSetNameTemp(const char *s) { strcpy(FReq_NameTemp, s); }
"#,
        },
        RefGroup {
            name: "wavrender",
            files: &["ft2_wav_renderer.c"],
            symbols: &[
                "cbToggleWavRenderIndividualTracks", "setWavRenderFrequency", "setWavRenderBitDepth",
                "updateWavRendererSettings", "drawWavRenderer", "showWavRenderer", "hideWavRenderer", "exitWavRenderer",
                "pbWavRender", "pbWavExit", "pbWavFreqUp", "pbWavFreqDown", "pbWavAmpUp", "pbWavAmpDown",
                "pbWavSongStartUp", "pbWavSongStartDown", "pbWavSongEndUp", "pbWavSongEndDown", "resetWavRenderer",
                "rbWavRenderBitDepth16", "rbWavRenderBitDepth32", "dump_TickReplayer",
            ],
            hooks: r#"
// test hook: the original's statics as text (same format as ft2_wav_renderer.rs's test_dump())
const char *ref_wavRendererDump(void)
{
	static char buf[256];
	snprintf(buf, sizeof (buf), "individual=%d bits=%d start=%d stop=%d amp=%d freq=%u",
		renderIndividualTracks, WDBitDepth, WDStartPos, WDStopPos, WDAmp, WDFrequency);
	return buf;
}
"#,
        },
        RefGroup {
            name: "palette",
            files: &["ft2_palette.c"],
            symbols: &[
                "cfg_ColorNum", "setPalette", "sbPalRPos", "sbPalGPos", "sbPalBPos", "sbPalContrastPos",
                "configPalRDown", "configPalRUp", "configPalGDown", "configPalGUp", "configPalBDown", "configPalBUp",
                "configPalContDown", "configPalContUp", "showPaletteEditor", "rbConfigPalPatternText",
                "rbConfigPalBlockMark", "rbConfigPalTextOnBlock", "rbConfigPalMouse", "rbConfigPalDesktop",
                "rbConfigPalButttons", "rbConfigPalArctic", "rbConfigPalLitheDark", "rbConfigPalAuroraBorealis",
                "rbConfigPalRose", "rbConfigPalBlues", "rbConfigPalDarkMode", "rbConfigPalGold", "rbConfigPalViolent",
                "rbConfigPalHeavyMetal", "rbConfigPalWhyColors", "rbConfigPalJungle", "rbConfigPalUserDefined",
            ],
            hooks: r#"
// test hook: the original's statics as text (same format as ft2_palette.rs's test_dump())
const char *ref_paletteDump(void)
{
	static char buf[512];
	int n = snprintf(buf, sizeof (buf), "num=%d r=%d g=%d b=%d c=%d contrast=[", cfg_ColorNum, cfg_Red, cfg_Green, cfg_Blue, cfg_Contrast);
	for (int i = 0; i < 12; i++)
		n += snprintf(buf+n, sizeof (buf)-n, "%s[%d, %d]", i ? ", " : "", palContrast[i][0], palContrast[i][1]);
	snprintf(buf+n, sizeof (buf)-n, "]");
	return buf;
}
"#,
        },
        RefGroup {
            name: "about",
            files: &["ft2_about.c"],
            symbols: &["renderAboutScreenFrame", "initAboutScreen", "showAboutScreen", "hideAboutScreen", "exitAboutScreen"],
            hooks: r#"
// test hook: the original's starfield state as text (same format as ft2_about.rs's test_dump())
const char *ref_aboutDump(void)
{
	static char buf[NUM_STARS * 32 + 512];
	union { float f; uint32_t u; } rx = { starRotation.x }, ry = { starRotation.y }, rz = { starRotation.z };
	int n = snprintf(buf, sizeof (buf), "rot=%08x %08x %08x m=%d %d %d %d %d %d %d %d %d text3=%s", rx.u, ry.u, rz.u,
		starMatrix.x.x, starMatrix.x.y, starMatrix.x.z, starMatrix.y.x, starMatrix.y.y, starMatrix.y.z,
		starMatrix.z.x, starMatrix.z.y, starMatrix.z.z, customText3);
	for (int i = 0; i < NUM_STARS; i++)
		n += snprintf(buf+n, sizeof (buf)-n, " %d,%d,%d,%d", starPoints[i].x, starPoints[i].y, starPoints[i].z, lastStarPos[i]);
	return buf;
}
void ref_aboutGetMatrix(int16_t *m) { memcpy(m, &starMatrix, sizeof (starMatrix)); }
"#,
        },
        RefGroup {
            name: "help",
            files: &["ft2_help.c"], // (+ helpdata/ft2_help_data.h next to it)
            symbols: &[
                "helpScrollUp", "helpScrollDown", "helpScrollSetPos", "showHelpScreen", "hideHelpScreen", "exitHelpScreen",
                "initFTHelp", "windUpFTHelp", "rbHelpFeatures", "rbHelpEffects", "rbHelpKeybindings",
                "rbHelpHowToUseFT2", "rbHelpFAQ", "rbHelpKnownBugs",
            ],
            hooks: r#"
// test hooks: the parsed pages and state as text (same format as ft2_help.rs's test_dump()), the help data
static char helpDumpBuf[1 << 21];
const char *ref_helpDump(void)
{
	char *d = helpDumpBuf, *e = helpDumpBuf + sizeof (helpDumpBuf);
	d += snprintf(d, e-d, "num=%d line=%d lens=[", fHlp_Num, fHlp_Line);
	for (int i = 0; i < MAX_SUBJ; i++)
		d += snprintf(d, e-d, "%s%d", i ? ", " : "", subjLen[i]);
	d += snprintf(d, e-d, "]\n");
	for (int n = 0; n < MAX_SUBJ; n++)
	{
		for (int i = 0; subjPtrArr[n] != NULL && i < subjLen[n]; i++)
		{
			const helpRec *r = &subjPtrArr[n][i];
			if (r->noLine)
				d += snprintf(d, e-d, "%d.%d noline\n", n, i);
			else
				d += snprintf(d, e-d, "%d.%d big=%d col=%d x=%d %.100s\n", n, i, r->bigFont, r->color, r->xPos, r->text);
		}
	}
	return helpDumpBuf;
}
const uint8_t *ref_helpData(int32_t *len) { *len = (int32_t)sizeof (helpData); return helpData; }
"#,
        },
        RefGroup {
            name: "nibbles",
            files: &["ft2_nibbles.c"],
            symbols: &[
                "nibblesKeyAdministrator", "moveNibblesPlayers", "showNibblesScreen", "hideNibblesScreen",
                "exitNibblesScreen", "pbNibbles", "nibblesPlay", "nibblesHelp", "nibblesHighScore", "nibblesExit",
                "nibblesSet1Player", "nibblesSet2Players", "nibblesSetNovice", "nibblesSetAverage", "nibblesSetPro",
                "nibblesSetTriton", "nibblesToggleSurround", "nibblesToggleGrid", "nibblesToggleWrap",
                "testNibblesCheatCodes",
            ],
            hooks: r#"
// test hook: the original's game state as text (same format as ft2_nibbles.rs's test_dump())
static char nibblesDumpBuf[65536];
const char *ref_nibblesDump(void)
{
	char *d = nibblesDumpBuf, *e = nibblesDumpBuf + sizeof (nibblesDumpBuf);
	d += snprintf(d, e-d, "eternal=%d cheat=%d speed=%d tick=%d speed60=%d level=%d dir=%d,%d len=%d,%d num=%d at=%d,%d noclear=%d,%d lives=%d,%d score=%d,%d buf=%d:[",
		NI_EternalLives, NI_CheatIndex, NI_CurSpeed, NI_CurTick60Hz, NI_CurSpeed60Hz, NI_Level, NI_P1Dir, NI_P2Dir,
		NI_P1Len, NI_P2Len, NI_Number, NI_NumberX, NI_NumberY, NI_P1NoClear, NI_P2NoClear, NI_P1Lives, NI_P2Lives,
		NI_P1Score, NI_P2Score, nibblesBuffer[0].length);
	for (int i = 0; i < 8; i++) d += snprintf(d, e-d, "%s%d", i ? ", " : "", nibblesBuffer[0].data[i]);
	d += snprintf(d, e-d, "],%d:[", nibblesBuffer[1].length);
	for (int i = 0; i < 8; i++) d += snprintf(d, e-d, "%s%d", i ? ", " : "", nibblesBuffer[1].data[i]);
	d += snprintf(d, e-d, "]\n");
	for (int x = 0; x < 51; x++)
		for (int y = 0; y < 23; y++)
			d += snprintf(d, e-d, "%02x", NI_Screen[x][y]);
	d += snprintf(d, e-d, "\n");
	for (int i = 0; i < 256; i++)
		d += snprintf(d, e-d, "%d,%d %d,%d;", NI_P1[i].x, NI_P1[i].y, NI_P2[i].x, NI_P2[i].y);
	return nibblesDumpBuf;
}
"#,
        },
        RefGroup {
            // audio/MIDI device selectors and sampling; their SDL and MIDI
            // backend calls go to the Rust tests' fakes
            name: "selectors",
            files: &["ft2_audioselector.c", "ft2_midi.c", "ft2_sampling.c"],
            symbols: &[
                "getAudioOutputDeviceFromConfig", "getAudioInputDeviceFromConfig", "saveAudioDevicesToConfig",
                "drawAudioOutputList", "drawAudioInputList", "testAudioDeviceListsMouseDown", "freeAudioDeviceLists",
                "freeAudioDeviceSelectorBuffers", "setToDefaultAudioOutputDevice", "setToDefaultAudioInputDevice",
                "rescanAudioDevices", "scrollAudInputDevListUp", "scrollAudInputDevListDown", "scrollAudOutputDevListUp",
                "scrollAudOutputDevListDown", "sbAudOutputSetPos", "sbAudInputSetPos",
                "midi", "closeMidiInDevice", "freeMidiIn", "initMidiIn", "openMidiInDevice", "recordMIDIEffect",
                "saveMidiInputDeviceToConfig", "setMidiInputDeviceFromConfig", "freeMidiInputDeviceList",
                "rescanMidiInputDevices", "drawMidiInputList", "scrollMidiInputDevListUp", "scrollMidiInputDevListDown",
                "sbMidiInputSetPos", "testMidiInputDeviceListMouseDown", "initMidiFunc",
                "startSampling", "stopSampling", "handleSamplingUpdates",
                "SDL_GetNumAudioDevices=ft2_testGetNumAudioDevices", "SDL_GetAudioDeviceName=ft2_testGetAudioDeviceName",
                "setNewAudioSettings=ft2_testSetNewAudioSettings",
                "SDL_OpenAudioDevice=ft2_testOpenAudioDevice", "SDL_CloseAudioDevice=ft2_testCloseAudioDevice",
                "SDL_PauseAudioDevice=ft2_testPauseAudioDevice",
                "ft2rs_midi_in_init=ft2_test_midi_in_init", "ft2rs_midi_in_free=ft2_test_midi_in_free",
                "ft2rs_midi_in_is_init=ft2_test_midi_in_is_init", "ft2rs_midi_in_port_count=ft2_test_midi_in_port_count",
                "ft2rs_midi_in_port_name=ft2_test_midi_in_port_name", "ft2rs_midi_in_open=ft2_test_midi_in_open",
                "ft2rs_midi_in_close=ft2_test_midi_in_close",
            ],
            hooks: r#"
// test hooks into the originals' statics (same formats as the Rust test_dump()s)
const char *ref_midiDump(void)
{
	static char buf[64];
	snprintf(buf, sizeof (buf), "opened=%d valid=%d", (int)midiDeviceOpened, (int)recMIDIValidChn);
	return buf;
}
void ref_midiInCallback(const uint8_t *message, size_t messageSize) { midiInCallback(message, messageSize); }
static unsigned long long ref_previewSum(int16_t b[2][PREVIEW_SAMPLES])
{
	unsigned long long h = 0;
	for (int i = 0; i < 2; i++)
		for (int j = 0; j < PREVIEW_SAMPLES; j++)
			h = h*31 + (uint16_t)b[i][j];
	return h;
}
const char *ref_samplingDump(void)
{
	static char buf[512];
	snprintf(buf, sizeof (buf), "stereo=%d draw=%d oom=%d noroom=%d sampled=%d bufsize=%d curbuf=%d oldpos=%d len=%d rate=%u dev=%u prevL=%llx prevR=%llx",
		(int)sampleInStereo, (int)drawSamplingBufferFlag, (int)outOfMemoryFlag, (int)noMoreRoomFlag, samplesSampled,
		samplingBufferSize, currPreviewBufNum, oldPreviewSmpPos, currSampleLen, samplingRate, (unsigned)recordDev,
		ref_previewSum(previewBufL), ref_previewSum(previewBufR));
	return buf;
}
// (the original keeps the previous session's sample pointers; the Rust clears them, see C_BUGS.md)
void ref_samplingClearPointers(void) { smpL = smpR = NULL; }
"#,
        },
        RefGroup {
            name: "draw",
            files: &["ft2_bmp.c", "ft2_gui.c"],
            symbols: &[
                "bigCharOut", "bigTextOut", "bigTextOutShadow", "blit", "blit32", "blitClipX", "blitFast",
                "blitFastClipX", "bmp", "charOut", "charOutBg", "charOutClipX", "charOutOutlined", "charOutShadow",
                "charWidth", "charWidth16", "clearRect", "drawFramework", "drawGUIOnRunTime", "fillRect", "freeBMPs",
                "hexOut", "hexOutBg", "hexOutShadow", "hideTopLeftMainScreen", "hideTopLeftScreen",
                "hideTopRightMainScreen", "hideTopScreen", "hLine", "hLineDouble", "line", "loadBMPs",
                "setOldTopLeftScreenFlag", "setupGUI", "showBottomScreen", "showTopLeftMainScreen",
                "showTopRightMainScreen", "showTopScreen", "textNWidth", "textOut", "textOutClipX", "textOutFixed",
                "textOutShadow", "textOutTiny", "textOutTinyOutline", "textWidth", "textWidth16",
                "unstuckLastUsedGUIElement", "vLine", "vLineDouble",
            ],
            hooks: "",
        },
        RefGroup {
            name: "pattdraw",
            files: &["ft2_pattern_draw.c"],
            symbols: &["updatePattFontPtrs", "drawPatternBorders", "writePattern", "pattTwoHexOut"],
            hooks: "",
        },
        RefGroup {
            name: "trim",
            files: &["ft2_trim.c"],
            symbols: &[
                "drawTrimScreen", "hideTrimScreen", "showTrimScreen", "toggleTrimScreen", "setInitialTrimFlags",
                "trimThreadDone", "resetTrimSizes", "cbTrimUnusedPatt", "cbTrimUnusedInst", "cbTrimUnusedSamp",
                "cbTrimUnusedChans", "cbTrimUnusedSmpData", "cbTrimSmpsTo8Bit", "pbTrimCalc", "pbTrimDoTrim",
            ],
            hooks: r#"
// test hooks: the original's statics as text (same format as ft2_trim.rs's test_dump()), formatBytes()
const char *ref_trimDump(void)
{
	static char buf[256];
	snprintf(buf, sizeof (buf), "flags=%d%d%d%d%d%d sizes=%lld %lld %lld", removePatt, removeInst, removeSamp,
		removeChans, removeSmpDataAfterLoop, convSmpsTo8Bit, (long long)xmSize64, (long long)xmAfterTrimSize64,
		(long long)spaceSaved64);
	return buf;
}

const char *ref_formatBytes(uint64_t bytes, bool roundUp)
{
	return formatBytes(bytes, roundUp);
}
"#,
        },
        RefGroup {
            name: "smpfx",
            files: &["ft2_smpfx.c"],
            symbols: &[
                "clearSampleUndo", "cbSfxNormalization", "pbSfxCyclesUp", "pbSfxCyclesDown", "pbSfxTriangle", "pbSfxSaw",
                "pbSfxSine", "pbSfxSquare", "drawFilterResonance", "pbSfxResoUp", "pbSfxResoDown", "pbSfxLowPass",
                "pbSfxHighPass", "sfxPreviewFilter", "pbSfxSubBass", "pbSfxSubTreble", "pbSfxAddBass", "pbSfxAddTreble",
                "pbSfxSetAmp", "pbSfxUndo", "hideSampleEffectsScreen", "pbEffects",
            ],
            hooks: r#"
// test hook: the original's statics as text (same format as ft2_smpfx.rs's test_dump())
void ref_smpfxDisplay(bool *n, int32_t *cycles, int32_t *reso)
{
	*n = normalization;
	*cycles = smpCycles;
	*reso = filterResonance;
}

const char *ref_smpfxDump(void)
{
	static char buf[512];
	uint32_t h = 0;
	const uint8_t *d = NULL;
	uint32_t n = 0;
	if (sampleUndo.smpData16 != NULL) { d = (const uint8_t *)sampleUndo.smpData16; n = sampleUndo.length * 2; }
	else if (sampleUndo.smpData8 != NULL) { d = (const uint8_t *)sampleUndo.smpData8; n = sampleUndo.length; }
	for (uint32_t i = 0; i < n; i++)
		h = (h * 31) + d[i];
	snprintf(buf, sizeof (buf), "norm=%d type=%d lp=%d hp=%d reso=%d cycles=%d wave=%d amp=%d undo=%d %d %d %d %d %u %u %u %08x",
		normalization, lastFilterType, lastLpCutoff, lastHpCutoff, filterResonance, smpCycles, lastWaveLength, lastAmp,
		sampleUndo.filled, sampleUndo.keepSampleMark, sampleUndo.flags, sampleUndo.undoInstr, sampleUndo.undoSmp,
		sampleUndo.length, sampleUndo.loopStart, sampleUndo.loopLength, h);
	return buf;
}
"#,
        },
        RefGroup {
            name: "features",
            files: &["ft2_sample_ed_features.c"],
            symbols: &[
                "pbSampleResample", "pbSampleEcho", "pbSampleMix", "pbSampleVolume", "handleEchoToolPanic",
                // the dialog threads and input go through ft2_sample_ed_features.rs's test hooks
                "SDL_CreateThread=ft2_testCreateThread", "SDL_DetachThread=ft2_testDetachThread",
                "readInput=ft2_testReadInput",
            ],
            hooks: r#"
// test hook: the original's statics as text (same format as ft2_sample_ed_features.rs's test_dump())
const char *ref_featuresDump(void)
{
	static char buf[512];
	snprintf(buf, sizeof (buf), "stop=%d mem=%d exit=%d oom=%d reSmp=%d bal=%d nEcho=%d vol=%d dist=%d start=%.6f end=%.6f",
		stopThread, echo_AddMemory, exitFlag, outOfMemory, smpEd_RelReSmp, mix_Balance, echo_nEcho, echo_VolChange,
		echo_Distance, dVol_StartVol, dVol_EndVol);
	return buf;
}
"#,
        },
        RefGroup {
            name: "edit",
            files: &["ft2_edit.c"],
            symbols: &[
                "handleEditKeys", "recordNote", "testNoteKeysRelease", "writeToMacroSlot", "writeFromMacroSlot",
                "insertPatternNote", "insertPatternLine", "deletePatternNote", "deletePatternLine", "scaleFadeVolumeTrack",
                "scaleFadeVolumePattern", "scaleFadeVolumeBlock", "toggleCopyMaskEnable", "toggleCopyMask0",
                "toggleCopyMask1", "toggleCopyMask2", "toggleCopyMask3", "toggleCopyMask4", "togglePasteMask0",
                "togglePasteMask1", "togglePasteMask2", "togglePasteMask3", "togglePasteMask4", "toggleTranspMask0",
                "toggleTranspMask1", "toggleTranspMask2", "toggleTranspMask3", "toggleTranspMask4", "trackTranspCurInsUp",
                "trackTranspCurInsDn", "trackTranspCurIns12Up", "trackTranspCurIns12Dn", "trackTranspAllInsUp",
                "trackTranspAllInsDn", "trackTranspAllIns12Up", "trackTranspAllIns12Dn", "pattTranspCurInsUp",
                "pattTranspCurInsDn", "pattTranspCurIns12Up", "pattTranspCurIns12Dn", "pattTranspAllInsUp",
                "pattTranspAllInsDn", "pattTranspAllIns12Up", "pattTranspAllIns12Dn", "songTranspCurInsUp",
                "songTranspCurInsDn", "songTranspCurIns12Up", "songTranspCurIns12Dn", "songTranspAllInsUp",
                "songTranspAllInsDn", "songTranspAllIns12Up", "songTranspAllIns12Dn", "blockTranspCurInsUp",
                "blockTranspCurInsDn", "blockTranspCurIns12Up", "blockTranspCurIns12Dn", "blockTranspAllInsUp",
                "blockTranspAllInsDn", "blockTranspAllIns12Up", "blockTranspAllIns12Dn", "cutTrack", "copyTrack",
                "pasteTrack", "cutPattern", "copyPattern", "pastePattern", "cutBlock", "copyBlock", "pasteBlock",
                "remapBlock", "remapTrack", "remapPattern", "remapSong"
            ],
            hooks: r#"
// test hook: the original's statics as text (same format as ft2_edit.rs's test_dump())
static uint32_t hashNotes(const note_t *n, size_t count)
{
	const uint8_t *b = (const uint8_t *)n;
	uint32_t h = 0;
	for (size_t i = 0; i < count * sizeof (note_t); i++)
		h = (h * 31) + b[i];
	return h;
}

const char *ref_editDump(void)
{
	static char buf[512];
	snprintf(buf, sizeof (buf), "fk=%.6f,%.6f blk=%d ptnLen=%d trkLen=%d markSize=%d,%d blkBuf=%08x ptnBuf=%08x trkBuf=%08x",
		dVolScaleFK1, dVolScaleFK2, blockCopied, ptnBufLen, trkBufLen, markXSize, markYSize,
		hashNotes(blkCopyBuff, MAX_PATT_LEN * MAX_CHANNELS), hashNotes(ptnCopyBuff, MAX_PATT_LEN * MAX_CHANNELS),
		hashNotes(trackCopyBuff, MAX_PATT_LEN));
	return buf;
}
"#,
        },
        RefGroup {
            name: "pattern_ed",
            files: &["ft2_pattern_ed.c"],
            symbols: &[
                "allocatePattern", "changeBadgeType", "changeLogoType", "chanLeft", "chanRight", "checkMarkLimits",
                "clearPattMark", "cursorChannelLeft", "cursorChannelRight", "cursorLeft", "cursorRight", "cursorTabLeft",
                "cursorTabRight", "drawAdvEdit", "drawEditPattern", "drawGlobalVol", "drawIDAdd", "drawPatternLength",
                "drawPlaybackTime", "drawPosEdNums", "drawSongBPM", "drawSongLength", "drawSongLoopStart", "drawSongName",
                "drawSongSpeed", "drawTranspose", "exitPatternEditorExtended", "expandPattern", "getMaxVisibleChannels",
                "handlePatternDataMouseDown", "hideAdvEdit", "hideInstrumentSwitcher", "hidePatternEditor", "hideTranspose",
                "jumpToChannel", "keybPattMarkDown", "keybPattMarkLeft", "keybPattMarkRight", "keybPattMarkUp",
                "killPatternIfUnused", "loadPattern", "loadTrack", "mouseXToCh", "mouseYToRow", "patternEditorExtended",
                "pbAddChan", "pbBPMDown", "pbBPMUp", "pbDecAdd", "pbEditPattDown", "pbEditPattUp", "pbIncAdd",
                "pbPattLenDown", "pbPattLenUp", "pbPosEdDel", "pbPosEdIns", "pbPosEdLenDown", "pbPosEdLenUp",
                "pbPosEdPattDown", "pbPosEdPattUp", "pbPosEdPosDown", "pbPosEdPosUp", "pbPosEdRepSDown", "pbPosEdRepSUp",
                "pbSetInstrBank1", "pbSetInstrBank10", "pbSetInstrBank11", "pbSetInstrBank12", "pbSetInstrBank13",
                "pbSetInstrBank14", "pbSetInstrBank15", "pbSetInstrBank16", "pbSetInstrBank2", "pbSetInstrBank3",
                "pbSetInstrBank4", "pbSetInstrBank5", "pbSetInstrBank6", "pbSetInstrBank7", "pbSetInstrBank8",
                "pbSetInstrBank9", "pbSpeedDown", "pbSpeedUp", "pbSubChan", "pbSwapInstrBank", "pbToggleBadge",
                "pbToggleLogo", "pbZap", "resetChannelOffset", "resetPlaybackTime", "rowDown", "rowOneDownWrap",
                "rowOneUpWrap", "rowUp", "sampleListScrollDown", "sampleListScrollUp", "savePattern", "saveTrack",
                "sbPosEdPos", "sbSmpBankPos", "scrollChannelLeft", "scrollChannelRight", "setAdvEditCheckBoxes",
                "setChannelScrollPos", "setNewInstr", "showAdvEdit", "showInstrumentSwitcher", "showPatternEditor",
                "showTranspose", "shrinkPattern", "toggleAdvEdit", "togglePatternEditorExtended", "toggleTranspose",
                "updateAdvEdit", "updateInstrumentSwitcher", "updatePatternEditorGUI", "updatePatternWidth", "zapInstrs",
                "zapSong",
                // the C file defines pattMark; it becomes a pointer to the Rust one
                "pattMark=(*ft2_pattMarkPtr)",
                // the playback time too (the Rust GUI code draws it with the Rust values)
                "last_TimeH=(*ft2_ref_lastTimeH)", "last_TimeM=(*ft2_ref_lastTimeM)", "last_TimeS=(*ft2_ref_lastTimeS)",
            ],
            hooks: r#"
// (pattMark is the Rust one, through this pointer: see "pattMark=" above)
// test hook: the original's statics as text (same format as ft2_pattern_ed.rs's test_dump())
void ref_patternEdBindTime(int32_t *h, int32_t *m, int32_t *s)
{
	ft2_ref_lastTimeH = h;
	ft2_ref_lastTimeM = m;
	ft2_ref_lastTimeS = s;
}

void ref_patternEdGetStatics(int32_t v[11])
{
	v[0] = lastChMark; v[1] = lastRowMark; v[2] = lastMarkX1; v[3] = lastMarkX2; v[4] = lastMarkY1; v[5] = lastMarkY2;
	v[6] = lastMouseX; v[7] = lastMouseY; v[8] = last_TimeH; v[9] = last_TimeM; v[10] = last_TimeS;
}

void ref_patternEdSetStatics(const int32_t v[11])
{
	lastChMark = (int8_t)v[0]; lastRowMark = (int16_t)v[1]; lastMarkX1 = v[2]; lastMarkX2 = v[3]; lastMarkY1 = v[4];
	lastMarkY2 = v[5]; lastMouseX = v[6]; lastMouseY = v[7]; last_TimeH = v[8]; last_TimeM = v[9]; last_TimeS = v[10];
}

const char *ref_patternEdDump(void)
{
	static char buf[256];
	snprintf(buf, sizeof (buf), "lastCh=%d lastRow=%d lastMark=%d,%d,%d,%d lastMouse=%d,%d time=%d:%d:%d", lastChMark,
		lastRowMark, lastMarkX1, lastMarkX2, lastMarkY1, lastMarkY2, lastMouseX, lastMouseY, last_TimeH, last_TimeM,
		last_TimeS);
	return buf;
}
"#,
        },
        RefGroup {
            name: "inst_ed",
            files: &["ft2_inst_ed.c"],
            symbols: &[
                "cbInstMidiEnable", "cbInstMuteComputer", "cbPEnv", "cbPEnvLoop", "cbPEnvSus", "cbVEnv",
                "cbVEnvLoop", "cbVEnvSus", "copyInstr", "drawInstEditorExt", "drawPiano", "drawSampleC4Hz",
                "exitInstEditor", "fadeoutDown", "fadeoutUp", "fileIsInstr", "ftuneDown", "ftuneUp",
                "handleInstEditorRedrawing", "hideInstEditor", "hideInstEditorExt", "loadInstr", "midiBendDown",
                "midiBendUp", "midiChDown", "midiChUp", "midiPrgDown", "midiPrgUp", "panDown", "panEnvAdd",
                "panEnvDel", "panEnvRepEDown", "panEnvRepEUp", "panEnvRepSDown", "panEnvRepSUp", "panEnvSusDown",
                "panEnvSusUp", "panPreDef1", "panPreDef2", "panPreDef3", "panPreDef4", "panPreDef5", "panPreDef6",
                "panUp", "rbVibWaveRampDown", "rbVibWaveRampUp", "rbVibWaveSine", "rbVibWaveSquare", "redrawPiano",
                "relativeNoteDown", "relativeNoteOctDown", "relativeNoteOctUp", "relativeNoteUp",
                "sanitizeInstrument", "saveInstr", "sbMidiBendPos", "sbMidiChPos", "sbMidiPrgPos",
                "setFadeoutScroll", "setFinetuneScroll", "setPanningScroll", "setVibDepthScroll",
                "setVibSpeedScroll", "setVibSweepScroll", "setVolumeScroll", "showInstEditor", "showInstEditorExt",
                "testInstrPanEnvMouseDown", "testInstrSwitcherMouseDown", "testInstrVolEnvMouseDown",
                "testPianoKeysMouseDown", "toggleInstEditor", "toggleInstEditorExt", "updateInstEditor",
                "updateNewInstrument", "updateNewSample", "vibDepthDown", "vibDepthUp", "vibSpeedDown", "vibSpeedUp",
                "vibSweepDown", "vibSweepUp", "volDown", "volEnvAdd", "volEnvDel", "volEnvRepEDown", "volEnvRepEUp",
                "volEnvRepSDown", "volEnvRepSUp", "volEnvSusDown", "volEnvSusUp", "volPreDef1", "volPreDef2",
                "volPreDef3", "volPreDef4", "volPreDef5", "volPreDef6", "volUp", "xchgInstr",
                // the statics are the Rust ones, through pointers (the Rust GUI code calls the Rust functions)
                "updateVolEnv=(*ft2_ref_updateVolEnv)", "updatePanEnv=(*ft2_ref_updatePanEnv)",
                "pianoKeyStatus=(*ft2_ref_pianoKeyStatus)", "lastMouseX=(*ft2_ref_lastMouseX)",
                "lastMouseY=(*ft2_ref_lastMouseY)", "saveMouseX=(*ft2_ref_saveMouseX)", "saveMouseY=(*ft2_ref_saveMouseY)",
                "saveInstrNum=(*ft2_ref_saveInstrNum)",
                // the load/save/copy threads go through ft2_sample_ed_features.rs's test hooks
                "SDL_CreateThread=ft2_testCreateThread", "SDL_DetachThread=ft2_testDetachThread",
            ],
            hooks: r#"
// test hook: point the C file's statics at the Rust ones
void ref_instEdBind(volatile bool *updVol, volatile bool *updPan, bool (*keys)[96], int32_t *mouseXY[4], uint16_t *insNum)
{
	ft2_ref_updateVolEnv = updVol;
	ft2_ref_updatePanEnv = updPan;
	ft2_ref_pianoKeyStatus = keys;
	ft2_ref_lastMouseX = mouseXY[0];
	ft2_ref_lastMouseY = mouseXY[1];
	ft2_ref_saveMouseX = mouseXY[2];
	ft2_ref_saveMouseY = mouseXY[3];
	ft2_ref_saveInstrNum = insNum;
}
"#,
        },
        RefGroup {
            name: "sample_ed",
            files: &["ft2_sample_ed.c"],
            symbols: &[
                "allocateSmpData", "allocateSmpDataPtr", "clearCopyBuffer", "clearSample", "cloneSample", "copySmp",
                "drawSampleEditorExt", "exitSampleEditor", "fixDC", "fixSample", "freeSmpData", "freeSmpDataPtr",
                "getCurSample", "getSampleRangeEnd", "getSampleRangeLength", "getSampleRangeStart", "getSampleValue",
                "handleSampleDataMouseDown", "handleSampleEditorExtRedrawing", "handleSamplerRedrawing",
                "hideSampleEditor", "hideSampleEditorExt", "mouseZoomSampleDataIn", "mouseZoomSampleDataOut",
                "putSampleValue", "rangeAll", "rbSample16bit", "rbSample8bit", "rbSampleForwardLoop",
                "rbSampleNoLoop", "rbSamplePingpongLoop", "reallocateSmpData", "reallocateSmpDataPtr", "sampCopy",
                "sampCrop", "sampCut", "sampleBackwards", "sampleByteSwap", "sampleChangeSign", "sampleLine",
                "sampMinimize", "sampPaste", "sampPlayDisplay", "sampPlayNoteDown", "sampPlayNoteUp",
                "sampPlayRange", "sampPlayWave", "sampRepeatDown", "sampRepeatUp", "sampReplenDown", "sampReplenUp",
                "sampXFade", "sanitizeSample", "saveRange", "scrollSampleData", "scrollSampleDataLeft",
                "scrollSampleDataRight", "setSmpDataPtr", "showAll", "showRange", "showSampleEditor",
                "showSampleEditorExt", "smpEdStop", "testSmpEdMouseUp", "toggleSampleEditor",
                "toggleSampleEditorExt", "unfixSample", "updateSampleEditor", "updateSampleEditorSample",
                "writeSample", "xchgSmp", "zoomOut",
                // the statics (and smpEd_Rx1/2) are the Rust ones, through pointers: the Rust code
                // the C calls (the effects screen, the dialogs) uses those
                "smpEd_SysReqText=(*ft2_ref_smpEd_SysReqText)", "smpCopyBuff=(*ft2_ref_smpCopyBuff)",
                "updateLoopsOnMouseUp=(*ft2_ref_updateLoopsOnMouseUp)", "writeSampleFlag=(*ft2_ref_writeSampleFlag)",
                "smpCopyDidCopyWholeSample=(*ft2_ref_smpCopyDidCopyWholeSample)",
                "smpEd_OldSmpPosLine=(*ft2_ref_smpEd_OldSmpPosLine)", "smpEd_ViewSize=(*ft2_ref_smpEd_ViewSize)",
                "smpEd_ScrPos=(*ft2_ref_smpEd_ScrPos)", "smpCopySize=(*ft2_ref_smpCopySize)",
                "smpCopyBits=(*ft2_ref_smpCopyBits)", "old_Rx1=(*ft2_ref_old_Rx1)", "old_Rx2=(*ft2_ref_old_Rx2)",
                "old_ViewSize=(*ft2_ref_old_ViewSize)", "old_SmpScrPos=(*ft2_ref_old_SmpScrPos)",
                "lastMouseX=(*ft2_ref_lastMouseX)", "lastMouseY=(*ft2_ref_lastMouseY)",
                "lastDrawX=(*ft2_ref_lastDrawX)", "lastDrawY=(*ft2_ref_lastDrawY)",
                "mouseXOffs=(*ft2_ref_mouseXOffs)", "curSmpLoopStart=(*ft2_ref_curSmpLoopStart)",
                "curSmpLoopLength=(*ft2_ref_curSmpLoopLength)", "dScrPosScaled=(*ft2_ref_dScrPosScaled)",
                "dPos2ScrMul=(*ft2_ref_dPos2ScrMul)", "dScr2SmpPosMul=(*ft2_ref_dScr2SmpPosMul)",
                "smpCopySample=(*ft2_ref_smpCopySample)", "smpEd_Rx1=(*ft2_ref_smpEd_Rx1)",
                "smpEd_Rx2=(*ft2_ref_smpEd_Rx2)",
                // the threads go through ft2_sample_ed_features.rs's test hooks
                "SDL_CreateThread=ft2_testCreateThread", "SDL_DetachThread=ft2_testDetachThread",
            ],
            hooks: r#"
// test hook: point the C file's statics at the Rust ones (in ft2_sample_ed.rs's test_static_ptrs() order)
void ref_sampleEdBind(void **p)
{
	ft2_ref_smpEd_SysReqText = (char (*)[64])p[0];
	ft2_ref_smpCopyBuff = (int8_t **)p[1];
	ft2_ref_updateLoopsOnMouseUp = (bool *)p[2];
	ft2_ref_writeSampleFlag = (bool *)p[3];
	ft2_ref_smpCopyDidCopyWholeSample = (bool *)p[4];
	ft2_ref_smpEd_OldSmpPosLine = (int32_t *)p[5];
	ft2_ref_smpEd_ViewSize = (int32_t *)p[6];
	ft2_ref_smpEd_ScrPos = (int32_t *)p[7];
	ft2_ref_smpCopySize = (int32_t *)p[8];
	ft2_ref_smpCopyBits = (int32_t *)p[9];
	ft2_ref_old_Rx1 = (int32_t *)p[10];
	ft2_ref_old_Rx2 = (int32_t *)p[11];
	ft2_ref_old_ViewSize = (int32_t *)p[12];
	ft2_ref_old_SmpScrPos = (int32_t *)p[13];
	ft2_ref_lastMouseX = (int32_t *)p[14];
	ft2_ref_lastMouseY = (int32_t *)p[15];
	ft2_ref_lastDrawX = (int32_t *)p[16];
	ft2_ref_lastDrawY = (int32_t *)p[17];
	ft2_ref_mouseXOffs = (int32_t *)p[18];
	ft2_ref_curSmpLoopStart = (int32_t *)p[19];
	ft2_ref_curSmpLoopLength = (int32_t *)p[20];
	ft2_ref_dScrPosScaled = (double *)p[21];
	ft2_ref_dPos2ScrMul = (double *)p[22];
	ft2_ref_dScr2SmpPosMul = (double *)p[23];
	ft2_ref_smpCopySample = (sample_t *)p[24];
	ft2_ref_smpEd_Rx1 = (int32_t *)p[25];
	ft2_ref_smpEd_Rx2 = (int32_t *)p[26];
}
"#,
        },
        RefGroup {
            name: "keyboard",
            files: &["ft2_keyboard.c"],
            symbols: &[
                "keyDownHandler", "keyUpHandler", "readKeyModifiers", "scancodeKeyToNote",
                // the C file defines keyb; it becomes a pointer to the Rust one
                "keyb=(*ft2_ref_keyb)",
            ],
            hooks: r#"
// test hook: point the C file's keyb at the Rust one
void ref_keyboardBind(keyb_t *k)
{
	ft2_ref_keyb = k;
}
"#,
        },
        RefGroup {
            name: "events",
            files: &["ft2_events.c"],
            symbols: &[
                "readInput", "handleThreadEvents", "handleEvents", "setupCrashHandler", "handleWaitVblQuirk",
                // the test feeds the events (see ft2_events_ref_tests.rs)
                "SDL_PollEvent=ft2_testPollEvent",
            ],
            hooks: "",
        },
        RefGroup {
            name: "main",
            files: &["ft2_main.c"],
            symbols: &["ft2_c_main", "initializeVars", "cleanUpAndExit", "osxSetDirToProgramDirFromArgs"],
            hooks: r#"
// test hooks: the file's static functions
void ref_mainInitializeVars(void)
{
	ref_initializeVars();
}

#ifdef __APPLE__
void ref_mainOsxSetDir(char **argv)
{
	ref_osxSetDirToProgramDirFromArgs(argv);
}
#endif
"#,
        },
        RefGroup {
            name: "widget_tables",
            files: &["ft2_widget_tables.c"],
            symbols: &["checkBoxes", "radioButtons", "pushButtons", "scrollBars", "textBoxes"],
            hooks: "",
        },
    ];

    println!("cargo:rerun-if-env-changed=FT2_REF_DIR");
    for g in GROUPS {
        println!("cargo:rustc-check-cfg=cfg(ft2_ref_{})", g.name);
    }
    println!("cargo:rustc-check-cfg=cfg(ft2_ref_layout)");
    println!("cargo:rerun-if-env-changed=FT2_REF_DIR");
    let Ok(dir) = std::env::var("FT2_REF_DIR") else { return };

    // the test-only C in src/: the struct layout check and the test shim
    // (message box stand-ins, and the C program's variadic message boxes the
    // reference C calls)
    let mut b = cc::Build::new();
    for inc in &sdl.include_paths {
        b.include(inc);
        if let Some(parent) = inc.parent() {
            b.include(parent);
        }
    }
    for (k, v) in &sdl.defines {
        b.define(k, v.as_deref());
    }
    for f in ["src/ft2_layout.c", "src/ft2_test_shim.c"] {
        println!("cargo:rerun-if-changed={f}");
        b.file(f);
    }
    b.define("NDEBUG", None)
        .define("HAS_MIDI", None)
        .define("FT2_RUST", None)
        .flag_if_supported("-ffast-math")
        .warnings(false)
        .opt_level(3)
        .compile("ft2c_test");
    println!("cargo:rustc-cfg=ft2_ref_layout");

    for g in GROUPS {
        let paths: Vec<String> = g.files.iter().map(|f| format!("{dir}/{f}")).collect();
        if !paths.iter().all(|p| Path::new(p).exists()) {
            continue;
        }

        let mut b = cc::Build::new();
        for inc in &sdl.include_paths {
            b.include(inc);
            if let Some(parent) = inc.parent() {
                b.include(parent);
            }
        }
        // reference files include "../ft2_header.h" (mixer) or "ft2_header.h"
        b.include("src/mixer").include("src")
            .define("NDEBUG", None)
            .define("HAS_MIDI", None)
            .define("FT2_RUST", None)
            .flag_if_supported("-ffast-math")
            // (a static bound to a pointer keeps its initializer: "x=(*p)" with "= -1")
            .flag_if_supported("-Wno-int-conversion")
            .warnings(false)
            .opt_level(3);
        if g.name == "sample_ed" {
            // the sample editor's view positions and X-Fade computed as written: with -ffast-math
            // clang turns smpPos2Scr()'s (pos*mul + 0.5) - scaled into fma(pos, mul, 0.5 - scaled),
            // which rounds exact half pixels the other way (the Rust computes them as written)
            b.flag("-fno-fast-math").flag("-ffp-contract=off");
        }
        for sym in g.symbols {
            // "name=replacement" is defined as given; plain names become ref_<name>
            match sym.split_once('=') {
                Some((name, value)) => b.define(name, value),
                None => b.define(sym, format!("ref_{sym}").as_str()),
            };
        }
        for p in &paths {
            println!("cargo:rerun-if-changed={p}");
        }
        if g.hooks.is_empty() {
            for p in &paths {
                b.file(p);
            }
        } else {
            // one TU: #include the files (so quoted includes still resolve
            // next to them), then the hooks
            let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join(format!("ref_{}_wrap.c", g.name));
            let abs = |p: &str| std::fs::canonicalize(p).unwrap().display().to_string();
            let mut src: String = paths.iter().map(|p| format!("#include \"{}\"\n", abs(p))).collect();
            src.push_str(g.hooks);
            std::fs::write(&out, src).unwrap();
            b.file(&out);
        }
        b.compile(&format!("ft2c_ref_{}", g.name));
        println!("cargo:rustc-cfg=ft2_ref_{}", g.name);
    }
}

/// Today's date as C's `__DATE__` ("Mmm dd yyyy", day padded with a space).
/// Where SDL2 is: include directories, defines and version.
struct Sdl2 {
    include_paths: Vec<PathBuf>,
    defines: Vec<(String, Option<String>)>,
    version: String,
}

fn find_sdl2(target_os: &str) -> Sdl2 {
    if target_os == "windows" {
        return find_sdl2_windows();
    }
    println!("cargo:rerun-if-env-changed=SDL2_FRAMEWORK_DIR");
    if target_os == "macos" {
        if let Some(dir) = std::env::var_os("SDL2_FRAMEWORK_DIR") {
            return find_sdl2_framework(PathBuf::from(dir));
        }
    }
    // pkg-config gives -I.../include/SDL2, but the C code uses <SDL2/SDL.h>,
    // so the callers also add the parent of each include dir
    let lib = pkg_config::Config::new()
        .atleast_version("2.0.0")
        .probe("sdl2")
        .expect("SDL2 not found via pkg-config");
    Sdl2 {
        include_paths: lib.include_paths,
        defines: lib.defines.into_iter().collect(),
        version: lib.version,
    }
}

/// Windows: SDL2's development files (include/SDL2/*.h and the import
/// libraries, lib64/SDL2.lib or lib/ for 32-bit) from SDL2_DIR, by default the
/// copy in windows-sdl2/. The program needs SDL2.dll next to it
/// (release/win64/SDL2.dll, release/win32/SDL2.dll).
fn find_sdl2_windows() -> Sdl2 {
    println!("cargo:rerun-if-env-changed=SDL2_DIR");
    let dir = std::env::var_os("SDL2_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("windows-sdl2"));
    let wide = std::env::var("CARGO_CFG_TARGET_POINTER_WIDTH").unwrap() == "64";
    let libdir = dir.join(if wide { "lib64" } else { "lib" });
    assert!(libdir.join("SDL2.lib").exists(), "SDL2 not found: set SDL2_DIR (no {})", libdir.join("SDL2.lib").display());
    println!("cargo:rustc-link-search=native={}", libdir.display());
    println!("cargo:rustc-link-lib=dylib=SDL2");

    let include = dir.join("include/SDL2");
    Sdl2 { version: sdl_header_version(&include), include_paths: vec![include], defines: Vec::new() }
}

/// macOS app bundle: link SDL2.framework from SDL2_FRAMEWORK_DIR (the folder
/// holding it, e.g. the bundle's Contents/Frameworks) instead of pkg-config's
/// SDL2, and find it next to the executable at run time
/// (@executable_path/../Frameworks).
fn find_sdl2_framework(dir: PathBuf) -> Sdl2 {
    let headers = dir.join("SDL2.framework/Headers");
    assert!(headers.join("SDL.h").exists(), "no SDL2.framework in SDL2_FRAMEWORK_DIR ({})", dir.display());
    println!("cargo:rustc-link-search=framework={}", dir.display());
    println!("cargo:rustc-link-lib=framework=SDL2");
    println!("cargo:rustc-link-arg-bins=-Wl,-rpath,@executable_path/../Frameworks");
    // (the C includes <SDL2/SDL.h>: a folder named SDL2 holding the headers)
    let shim = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("sdl2-framework-include");
    let link = shim.join("SDL2");
    std::fs::create_dir_all(&shim).unwrap();
    let _ = std::fs::remove_file(&link);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&headers, &link).unwrap();
    #[cfg(not(unix))]
    panic!("SDL2_FRAMEWORK_DIR: build on macOS");
    Sdl2 { version: sdl_header_version(&headers), include_paths: vec![link], defines: Vec::new() }
}

/// "major.minor.patch" from the SDL_version.h in `include`.
fn sdl_header_version(include: &Path) -> String {
    let header = std::fs::read_to_string(include.join("SDL_version.h")).expect("SDL_version.h");
    let num = |name: &str| {
        header
            .lines()
            .find_map(|l| l.strip_prefix("#define ")?.trim().strip_prefix(name)?.trim().parse::<u32>().ok())
            .unwrap_or_else(|| panic!("{name} not in SDL_version.h"))
    };
    format!("{}.{}.{}", num("SDL_MAJOR_VERSION"), num("SDL_MINOR_VERSION"), num("SDL_PATCHLEVEL"))
}

fn build_date() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // days since 1970-01-01 -> civil date (Howard Hinnant's algorithm)
    let z = (secs / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {:>2} {}", MONTHS[(m - 1) as usize], d, y)
}
