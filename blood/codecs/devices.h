#ifndef REDUX_DEVICES_H
#define REDUX_DEVICES_H
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
/* List input endpoints without opening a media stream. Caller frees result. */
void *redux_devices_list(void);
int redux_devices_list_count(const void *list);
const char *redux_devices_list_name(const void *list, int index);
const char *redux_devices_list_description(const void *list, int index);
int redux_devices_list_kind(const void *list, int index);
void redux_devices_list_free(void *list);
/* Remux a local file into a new local file. Cancellation is checked per packet.
   Returns 1 after writing a complete trailer, 0 on error, -1 if cancelled. */
/* A selected DirectShow endpoint is opened only when recording is requested. */
int redux_devices_capture(const char *source, const char *destination, const int32_t *cancel, char *error, size_t error_size);
int redux_devices_remux(const char *source, const char *destination, const int32_t *cancel, char *error, size_t error_size);
#ifdef __cplusplus
}
#endif
#endif
