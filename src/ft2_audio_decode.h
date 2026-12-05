#pragma once

// MP3/FLAC/Ogg Vorbis decoding implemented in Rust (src/ft2_audio_decode.rs, using symphonia)

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

enum
{
	FT2RS_DECODE_OK = 0,
	FT2RS_DECODE_ERR_CORRUPT = 1,
	FT2RS_DECODE_ERR_MEMORY = 2,
	FT2RS_DECODE_ERR_UNSUPPORTED = 3
};

typedef struct ft2rs_pcm_t
{
	int32_t *data; // interleaved, frames*channels samples, in 'bitDepth' range
	uint64_t frames;
	uint32_t channels, sampleRate, bitDepth;

	// FLAC only: FT2 "riff" application block metadata
	bool hasPanning; uint8_t panning;
	bool hasVolume; uint8_t volume;
	bool hasLoop, loopPingPong; uint32_t loopStart, loopLength;
} ft2rs_pcm_t;

int32_t ft2rs_decode_mp3(const uint8_t *buf, size_t len, ft2rs_pcm_t *out);
int32_t ft2rs_decode_flac(const uint8_t *buf, size_t len, ft2rs_pcm_t *out);
int32_t ft2rs_decode_ogg(const uint8_t *buf, size_t len, ft2rs_pcm_t *out);
void ft2rs_pcm_free(ft2rs_pcm_t *pcm);
