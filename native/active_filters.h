#pragma once
#include <wchar.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Player MFC thread only. All returned strings belong to the snapshot; copy
   them before another call that rebuilds or closes it. */
typedef struct mpc_active_filter_info {
    const wchar_t *name, *clsid, *family;
    int owned, properties;
} mpc_active_filter_info;
typedef struct mpc_active_row_info {
    const wchar_t *id, *group, *name, *help, *disabled, *value, *factory;
    int kind, count;
} mpc_active_row_info;
typedef void (*mpc_active_pin_visitor)(void*, const wchar_t *name, int direction,
                                      const wchar_t *peer, const wchar_t *media);
int mpc_active_open(void);
int mpc_active_filter(int index, mpc_active_filter_info *info);
int mpc_active_select(int index);
int mpc_active_row(int index, mpc_active_row_info *info);
const wchar_t *mpc_active_choice(int row, int choice);
int mpc_active_set(const wchar_t *id, const wchar_t *value);
int mpc_active_pins(int index, void *context, mpc_active_pin_visitor visitor);
int mpc_active_external_properties(int index, void* owner);
const wchar_t *mpc_active_error(void);
void mpc_active_close(void);
#ifdef __cplusplus
}
#endif
