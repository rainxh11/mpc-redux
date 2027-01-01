#ifndef REDUX_CODEC_H
#define REDUX_CODEC_H
#include <stdint.h>
/* Opaque handles are passed as integers across the Blood C ABI. */
uint64_t redux_codec_open(uint64_t path);
uint64_t redux_codec_open_reader(uint64_t handle, uint64_t cancel, int32_t seekable);
uint64_t redux_codec_open_indexed(uint64_t params, uint64_t cancel);
int32_t redux_codec_cancelled(uint64_t cancel);
int32_t redux_codec_xa_layout(uint64_t ranges, uint64_t size);
void redux_codec_close(uint64_t h);
int32_t redux_codec_read(uint64_t h);
uint64_t redux_codec_format_name(uint64_t h);
int32_t redux_codec_attach_index(uint64_t h, uint64_t table, uint64_t count);
int32_t redux_codec_send(uint64_t h, int32_t kind, int32_t drain);
int32_t redux_codec_receive(uint64_t h, int32_t kind);
int32_t redux_codec_seek(uint64_t h, int64_t ms);
int32_t redux_codec_seek_ts_preroll(uint64_t h, int64_t ms);
int64_t redux_codec_info(uint64_t h, int32_t key);
int32_t redux_codec_icy(uint64_t h, int32_t packet, uint64_t out, int32_t limit);
uint64_t redux_codec_data(uint64_t h);
int64_t redux_codec_size(uint64_t h);
uint64_t redux_codec_error(uint64_t h);
int32_t redux_codec_state(uint64_t h, int32_t key);
void redux_codec_set_state(uint64_t h, int32_t key, int32_t value);
int32_t redux_codec_select(uint64_t h, int32_t kind, int32_t index);
int64_t redux_codec_track_info(uint64_t h, int32_t index, int32_t key);
int64_t redux_codec_program_info(uint64_t h, int32_t program, int32_t key);
uint64_t redux_codec_track_text(uint64_t h, int32_t index, int32_t key);
int64_t redux_codec_chapter_info(uint64_t h, int32_t index, int32_t key);
uint64_t redux_codec_chapter_text(uint64_t h, int32_t index);


int32_t redux_codec_flush_audio(uint64_t h);
uint64_t redux_codec_cancel_new(void);
void redux_codec_cancel_set(uint64_t h);
void redux_codec_cancel_free(uint64_t h);
uint64_t redux_codec_open_cancelable(uint64_t path, uint64_t cancel);
uint64_t redux_codec_open_mode(uint64_t path, uint64_t cancel, int32_t hardware);
uint64_t redux_codec_open_station(uint64_t path, uint64_t cancel);
int32_t redux_codec_hardware_preference(void);
int32_t redux_codec_hardware_eligible(uint64_t h);
int32_t redux_codec_hardware_enable(uint64_t h);
int64_t redux_codec_keyframe(uint64_t h, int32_t index);
int64_t redux_codec_monotonic_ms(void);
int32_t redux_codec_check_cancel(uint64_t h);
uint64_t redux_codec_open_error(void);
uint64_t redux_codec_ranges_new(void);
int32_t redux_codec_ranges_add(uint64_t ranges, uint64_t path, uint64_t offset, uint64_t length);
void redux_codec_ranges_free(uint64_t ranges);
uint64_t redux_codec_open_ranges(uint64_t ranges, uint64_t cancel);
#endif
