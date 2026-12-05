#pragma once

// MIDI input backend implemented in Rust (src/ft2_midi_backend.rs, using midir)

#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

typedef void (*ft2rs_midi_callback_t)(const uint8_t *message, size_t size);

bool ft2rs_midi_in_init(void);
void ft2rs_midi_in_free(void);
bool ft2rs_midi_in_is_init(void);
uint32_t ft2rs_midi_in_port_count(void);
char *ft2rs_midi_in_port_name(uint32_t port); // free() the result
bool ft2rs_midi_in_open(uint32_t port, ft2rs_midi_callback_t callback);
void ft2rs_midi_in_close(void);
