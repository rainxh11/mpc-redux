#pragma once
#include <stdint.h>
#include <stddef.h>
#include <wchar.h>
#ifdef __cplusplus
extern "C" {
#endif
/* GUI thread only. Strings are UTF-16. Indexes remain stable for this build.
   Values use 0/1 for booleans; choices use their numeric value. The returned
   string pointers are immutable and valid for the life of the process.
   Set applies immediately; the normal MPC-BE settings lifecycle saves changes. */
typedef struct mpc_option_info {
    const wchar_t *id;
    const wchar_t *group;
    const wchar_t *name;
    int32_t type; /* 0 boolean, 1 integer, 2 choice, 3 UTF-16 text */
    int32_t minimum;
    int32_t maximum;
    int32_t value;
    int32_t choice_count; int32_t factory;
} mpc_option_info;
int32_t mpc_option_text(int32_t index, int32_t factory, wchar_t* buffer, size_t n);
int32_t mpc_option_set_text(int32_t index, const wchar_t* value);
int32_t mpc_reset_subtitle_style(void);
int32_t mpc_set_subtitle_opacity(uint8_t opacity);
int32_t mpc_option_count(void);
int32_t mpc_option_get(int32_t index, mpc_option_info *info);
int32_t mpc_option_choice(int32_t index, int32_t choice_index, int32_t *value, const wchar_t **label);
/* Validates and applies one value. Returns 0 for invalid/unsupported values. */
int32_t mpc_option_set(int32_t index, int32_t value);
/* Posts a request to open the original dialog; success means queued, not shown. */
int32_t mpc_options_open_original(void);
#ifdef __cplusplus
}
#endif


