#pragma once
#include <stdint.h>
#include <stddef.h>
#include <wchar.h>
#ifdef __cplusplus
extern "C" {
#endif
/* All calls must run on the frame's MFC GUI thread. Strings are UTF-16.
   Functions return 1 on success, 0 on failure. Buffers are NUL terminated
   when capacity is nonzero. Track and chapter indices are zero-based. */
typedef struct mpc_snapshot {
    int32_t load_state; /* 0 closed, 1 loading, 2 loaded, 3 closing */
    int32_t play_state; /* 0 stopped, 1 paused, 2 playing, -1 unavailable */
    int64_t position_ms;
    int64_t duration_ms;
    int32_t volume; /* 0..100 */
    int32_t muted;
    int32_t subtitle_delay_ms;
    int32_t volume_step, launch_fullscreen, exit_focus, exit_end;
    int32_t ended, show_bars;
    int32_t control_bars, caption_mode, zero_hours, remaining_time;
    int32_t show_milliseconds, resync_open;
    uint32_t playlist_id;
    int32_t timeout, title_style, seek_style, tooltip, tooltip_position, preview_size, online_preview, can_preview, hide_cursor;
    int32_t gpu_decoding; /* active hardware video decoder, independent of the renderer */
    int32_t playlist_font_percent, toolbar_size;
    uint32_t logo_revision;
    int32_t flybar_enabled, flybar_pinned;
    int32_t on_top, audio_only, dvd;
    int32_t taskbar_enabled, has_playlist, can_skip, dvd_menu;
    int32_t can_repeat;
    int64_t repeat_a_ms, repeat_b_ms; /* -1 when unset, zero is a valid start */
} mpc_snapshot;
typedef struct mpc_interface {
    int32_t dark, menus, title, dialogs, brightness, red, green, blue;
    uint32_t face, outline; /* RGB */
} mpc_interface;
void mpc_interface_style(mpc_interface* out);
uint32_t mpc_taskbar_epoch(void);
int mpc_taskbar_light(void);
void mpc_taskbar_buttons(uint32_t enabled);
void mpc_toggle_flybar_pin(void);
int32_t mpc_toggle_clock(int32_t milliseconds);
/* A null path reads the effective player logo. A path previews a file without applying it. */
int32_t mpc_logo(const wchar_t* path, uint8_t* bgra, size_t capacity, uint32_t* width, uint32_t* height);
/* Read only explicit profile values, leaving the caller's defaults otherwise. */
void mpc_seek_defaults(int* previews, int* markers);
void mpc_seek_options(int previews, int markers);
int mpc_toggle_preview(void);
void mpc_end_preview(void);
int mpc_preview_seek(int64_t ms);
int mpc_preview_frame(uint8_t* out, size_t size);
typedef void (*mpc_path_visitor)(void*, const wchar_t*, size_t);
void mpc_take_drop(void* context, mpc_path_visitor visitor);
int32_t mpc_open(const wchar_t *path_or_url);
int32_t mpc_files(const wchar_t* const* paths, size_t count, int32_t append, int64_t start);
typedef void (*mpc_playlist_visitor)(void*, uint32_t, const wchar_t*, const wchar_t*, int, const wchar_t*);
void mpc_playlist(void* context, mpc_playlist_visitor visitor);
int32_t mpc_play_item(uint32_t id);
// Returns the previous DirectShow state, or -1 when no graph was loaded.
int32_t mpc_toggle_playback(void);
/* Physical client coordinates of the GPUI video surface. */
int32_t mpc_dvd_pointer(void* ui, int32_t x, int32_t y, int32_t activate);
/* Allowed DVD navigation actions, bit zero is ID_NAVIGATE_TITLEMENU. */
uint32_t mpc_dvd_commands(void);
int32_t mpc_play(void);
int32_t mpc_pause(void);
int32_t mpc_stop(void);
int32_t mpc_seek(int64_t position_ms);
int32_t mpc_set_volume(int32_t volume);
int32_t mpc_set_mute(int32_t muted);
void mpc_volume_wheel(int32_t fallback);
int32_t mpc_command(uint32_t command_id);
/* Current graph, independent of the default video size used for the next file.
   size and aspect are command IDs. Zero denotes a non-preset value. */
typedef struct mpc_video_framing {
    uint32_t size, aspect;
    int32_t keep_aspect, compensate, can_transform, can_flip, flipped, rotation;
} mpc_video_framing;
int32_t mpc_get_video_framing(mpc_video_framing* framing);
/* Active presenter capabilities, not the renderer selected for the next file.
   stats is -1 for binary statistics, otherwise an EVR/Sync detail level. */
typedef struct mpc_renderer_controls {
    int32_t can_evr, can_sync, can_stats, can_reset_stats;
    int32_t stats_enabled, tearing, exclusive, correction, vsync, internal;
    int32_t stereo, swapped, stats;
    double offset_ms;
} mpc_renderer_controls;
int32_t mpc_get_renderer_controls(mpc_renderer_controls* controls);
typedef struct mpc_track_controls {
    int32_t can_load_audio, can_audio, audio_delay, audio_shift, auto_volume;
    int32_t subtitle_delay, subtitle_step, can_delay, can_reload, can_style;
    int32_t enabled, default_style, forced_only, stereo, can_position, can_resize;
    int32_t can_load_subtitle, direct_vobsub;
    double gain, center;
} mpc_track_controls;
int32_t mpc_get_track_controls(mpc_track_controls* controls);
/* One result byte per input path, in picker order. A connected file can
   remain in the playlist even if the switcher rejected its activation. */
enum mpc_audio_load {
    MPC_AUDIO_FAILED = 0,
    MPC_AUDIO_SELECTED = 1,
    MPC_AUDIO_ALREADY_ATTACHED = 2,
    MPC_AUDIO_NOT_SELECTED = 3,
    MPC_AUDIO_STALE = 4
};
void mpc_load_audio(uint32_t playlist_id, const wchar_t* const* paths, size_t count, uint8_t* results);
/* Enumerate enabled commands and the current source's video streams/angles.
   Plain commands have a null label. The return value is the playback rate. */
typedef void (*mpc_playback_visitor)(void*, uint32_t, const wchar_t*, int32_t);
double mpc_playback_menu(void* context, mpc_playback_visitor visitor);
/* Positive playback rate in twentieths, from 3 (0.15x) to 80 (4x). */
int32_t mpc_set_playback_rate(int32_t ticks);
int32_t mpc_get_snapshot(mpc_snapshot *snapshot);
int32_t mpc_get_title(wchar_t *buffer, size_t capacity);
int32_t mpc_item_path(uint32_t id, wchar_t *buffer, size_t capacity);
int32_t mpc_get_path(wchar_t *buffer, size_t capacity);
int32_t mpc_get_error(wchar_t *buffer, size_t capacity);
int32_t mpc_chapter_count(void);
/* IDs are offsets into MPC-BE's current navigation list, not displayed row numbers.
   A null visitor releases the previous snapshot. The name is borrowed during the call. */
typedef void (*mpc_jump_visitor)(void*, int32_t kind, uint32_t id, const wchar_t* name,
                                 int64_t ms, int32_t selected, int32_t enabled);
int32_t mpc_jump_targets(void* context, mpc_jump_visitor visit);
int32_t mpc_jump_select(int32_t kind, uint32_t id);
int32_t mpc_jump_chapter(void);
int32_t mpc_chapter(int32_t index, int64_t *position_ms, wchar_t *name, size_t capacity);
/* The collector lends label and path only for the synchronous visit. */
typedef void (*mpc_track_visitor)(void*, int32_t id, const wchar_t* name, int32_t selected, int32_t external, const wchar_t* path);
int32_t mpc_audio_tracks(void *context, mpc_track_visitor visitor);
int32_t mpc_select_audio_track(int32_t index);
int32_t mpc_subtitle_tracks(void *context, mpc_track_visitor visitor);
int32_t mpc_select_subtitle_track(int32_t index);
int32_t mpc_subtitle_off(void);
/* 1 selected, 0 failed, -1 playlist item or graph replaced during the load. */
int32_t mpc_load_subtitle(uint32_t playlist_id, const wchar_t *path, const wchar_t *original, const wchar_t *video);
int32_t mpc_set_subtitle_delay(int32_t delay_ms);
typedef struct mpc_cue {
    int32_t start, end, preview_start, preview_end;
    uint32_t flags;
    int32_t layer, bitmap, charset;
    const wchar_t *text, *style, *actor, *effect, *font;
} mpc_cue;
void mpc_cue_session(int32_t begin);
uint64_t mpc_cues(void* context, void (*visitor)(void*, const mpc_cue*));
typedef void (*mpc_cue_style_visitor)(void*, const wchar_t* name, const wchar_t* font, int32_t charset);
/* Returns zero for a stale cue list. Pass zero for since to enumerate all styles. */
uint64_t mpc_cue_styles(uint64_t revision, uint64_t since, void* context, mpc_cue_style_visitor visitor);
/* Indices must be unique, in ascending order, from one mpc_cues snapshot. */
int32_t mpc_cue_edit(uint64_t revision, const size_t* indices, size_t count, int32_t action, const wchar_t* value);
void *mpc_frame_hwnd(void);
void *mpc_video_hwnd(void);
void mpc_restore_on_top(void);
#ifdef __cplusplus
}
#endif
