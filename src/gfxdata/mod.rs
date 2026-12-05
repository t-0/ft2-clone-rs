//! Embedded GUI graphics (port of `src/gfxdata/*.c`).
//!
//! The C kept each BMP in `src/gfxdata/bmp/` as a hand-converted byte
//! table; these embed the files themselves. They're RLE-compressed 4/8-bit
//! BMPs, unpacked at runtime by `ft2_bmp.c` (see `bmp/readme.txt`). Each
//! static keeps its C name and length (`ft2_gfxdata.h`), so a resized image
//! fails to build until the header agrees.

#![allow(non_upper_case_globals)]

// (was ft2_bmp_fonts.c)
#[no_mangle]
pub static buttonGfxBMP: [u8; 416] = *include_bytes!("bmp/buttonGfx.bmp");
#[no_mangle]
pub static font1BMP: [u8; 3272] = *include_bytes!("bmp/font1.bmp");
#[no_mangle]
pub static font2BMP: [u8; 10060] = *include_bytes!("bmp/font2.bmp");
#[no_mangle]
pub static font3BMP: [u8; 584] = *include_bytes!("bmp/font3.bmp");
#[no_mangle]
pub static font4BMP: [u8; 13604] = *include_bytes!("bmp/font4.bmp");
#[no_mangle]
pub static font6BMP: [u8; 532] = *include_bytes!("bmp/font6.bmp");
#[no_mangle]
pub static font7BMP: [u8; 472] = *include_bytes!("bmp/font7.bmp");
/// small font for piano key and Nibbles (snake food number)
#[no_mangle]
pub static font8BMP: [u8; 368] = *include_bytes!("bmp/font8.bmp");

// (was ft2_bmp_logo.c)
#[no_mangle]
pub static ft2AboutLogoBMP: [u8; 29204] = *include_bytes!("bmp/ft2AboutLogo.bmp");
#[no_mangle]
pub static ft2ByBadgesBMP: [u8; 1916] = *include_bytes!("bmp/ft2ByBadges.bmp");
#[no_mangle]
pub static ft2LogoBadgesBMP: [u8; 6260] = *include_bytes!("bmp/ft2LogoBadges.bmp");

// (was ft2_bmp_mouse.c)
#[no_mangle]
pub static mouseCursorsBMP: [u8; 3444] = *include_bytes!("bmp/mouseCursors.bmp");
#[no_mangle]
pub static mouseCursorBusyClockBMP: [u8; 1728] = *include_bytes!("bmp/mouseCursorBusyClock.bmp");
#[no_mangle]
pub static mouseCursorBusyGlassBMP: [u8; 6136] = *include_bytes!("bmp/mouseCursorBusyGlass.bmp");

// (was ft2_bmp_nibbles.c)
#[no_mangle]
pub static nibblesLogoBMP: [u8; 2252] = *include_bytes!("bmp/nibblesLogo.bmp");
#[no_mangle]
pub static nibblesStagesBMP: [u8; 11088] = *include_bytes!("bmp/nibblesStages.bmp");

// (was ft2_bmp_instr.c)
#[no_mangle]
pub static vibratoWaveformsBMP: [u8; 468] = *include_bytes!("bmp/vibratoWaveforms.bmp");
#[no_mangle]
pub static whitePianoKeysBMP: [u8; 2580] = *include_bytes!("bmp/whitePianoKeys.bmp");
#[no_mangle]
pub static blackPianoKeysBMP: [u8; 480] = *include_bytes!("bmp/blackPianoKeys.bmp");

// (was ft2_bmp_looppins.c)
#[no_mangle]
pub static loopPinsBMP: [u8; 6256] = *include_bytes!("bmp/loopPins.bmp");

// (was ft2_bmp_scopes.c)
#[no_mangle]
pub static scopeRecBMP: [u8; 120] = *include_bytes!("bmp/scopeRec.bmp");
#[no_mangle]
pub static scopeMuteBMP: [u8; 5068] = *include_bytes!("bmp/scopeMute.bmp");

// (was ft2_bmp_midi.c)
#[no_mangle]
pub static midiLogoBMP: [u8; 1544] = *include_bytes!("bmp/midilogo.bmp");

// (was ft2_bmp_gui.c)
#[no_mangle]
pub static checkboxGfxBMP: [u8; 776] = *include_bytes!("bmp/checkboxGfx.bmp");
#[no_mangle]
pub static radiobuttonGfxBMP: [u8; 404] = *include_bytes!("bmp/radiobuttonGfx.bmp");

#[cfg(test)]
mod tests {
    extern "C" {
        fn loadBMPs() -> bool;
    }

    /// The runtime BMP unpacker (ft2_bmp.c) accepts every embedded image.
    #[test]
    fn graphics_decode() {
        let _g = crate::test_support::lock_globals();
        assert!(unsafe { loadBMPs() });
    }

    /// Compares each image with a dump of the old C byte tables
    /// (`<name>BMP.bin` files in $FT2_GFX_DUMP_DIR).
    #[test]
    #[ignore]
    fn matches_old_c_tables() {
        let dir = std::env::var("FT2_GFX_DUMP_DIR").expect("FT2_GFX_DUMP_DIR");
        let all: &[(&str, &[u8])] = &[
            ("buttonGfxBMP", &super::buttonGfxBMP),
            ("font1BMP", &super::font1BMP),
            ("font2BMP", &super::font2BMP),
            ("font3BMP", &super::font3BMP),
            ("font4BMP", &super::font4BMP),
            ("font6BMP", &super::font6BMP),
            ("font7BMP", &super::font7BMP),
            ("font8BMP", &super::font8BMP),
            ("ft2AboutLogoBMP", &super::ft2AboutLogoBMP),
            ("ft2ByBadgesBMP", &super::ft2ByBadgesBMP),
            ("ft2LogoBadgesBMP", &super::ft2LogoBadgesBMP),
            ("mouseCursorsBMP", &super::mouseCursorsBMP),
            ("mouseCursorBusyClockBMP", &super::mouseCursorBusyClockBMP),
            ("mouseCursorBusyGlassBMP", &super::mouseCursorBusyGlassBMP),
            ("nibblesLogoBMP", &super::nibblesLogoBMP),
            ("nibblesStagesBMP", &super::nibblesStagesBMP),
            ("vibratoWaveformsBMP", &super::vibratoWaveformsBMP),
            ("whitePianoKeysBMP", &super::whitePianoKeysBMP),
            ("blackPianoKeysBMP", &super::blackPianoKeysBMP),
            ("loopPinsBMP", &super::loopPinsBMP),
            ("scopeRecBMP", &super::scopeRecBMP),
            ("scopeMuteBMP", &super::scopeMuteBMP),
            ("midiLogoBMP", &super::midiLogoBMP),
            ("checkboxGfxBMP", &super::checkboxGfxBMP),
            ("radiobuttonGfxBMP", &super::radiobuttonGfxBMP),
        ];
        for (name, data) in all {
            let c = std::fs::read(format!("{dir}/{name}.bin")).unwrap();
            assert_eq!(&c[..], *data, "{name}");
        }
        assert_eq!(all.len(), 25);
    }
}
