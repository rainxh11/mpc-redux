#ifndef REDUX_COLOR_PLANES_H
#define REDUX_COLOR_PLANES_H

#include <stdint.h>
#include <stddef.h>
#include <limits.h>
#include <math.h>
#include <string.h>
#include <libavutil/frame.h>
#include <libavutil/mem.h>
#include <libavutil/pixfmt.h>
#include <libavutil/mastering_display_metadata.h>

extern uint32_t redux_color_convert_frame(const uint8_t *, size_t, const uint8_t *, size_t,
    const uint8_t *, size_t, uint8_t *, size_t, uint32_t, uint32_t, uint32_t, uint32_t,
    uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, double, double, double, uint32_t);
extern uint32_t redux_color_plane_valid(uint64_t, uint64_t, uint64_t, int32_t,
    uint64_t, uint64_t, uint64_t, uint64_t);

typedef struct ColorPlane {
    const uint8_t *data;
    uint8_t *owned;
    size_t len;
    uint32_t pitch;
} ColorPlane;

/* Validate the entire strided image against the AVBufferRef containing row 0.
   Blood accepts positive pitches, so copy only a negative-stride plane. */
static int color_plane_read(AVFrame *f, int index, size_t rows, size_t rowbytes,
                            const uint8_t *output, size_t output_size, ColorPlane *p) {
    AVBufferRef *buffer = av_frame_get_plane_buffer(f, index);
    int stride = f->linesize[index];
    if (!buffer || !redux_color_plane_valid((uint64_t)(uintptr_t)buffer->data, buffer->size,
            (uint64_t)(uintptr_t)f->data[index], stride, rows, rowbytes,
            (uint64_t)(uintptr_t)output, output_size)) return 0;
    size_t pitch = (size_t)(stride < 0 ? -stride : stride);
    size_t span = (rows - 1) * pitch;
    size_t len = span + rowbytes;
    uintptr_t base = (uintptr_t)buffer->data, row = (uintptr_t)f->data[index];
    size_t offset = (size_t)(row - base);
    p->owned = NULL;
    if (stride > 0) {
        p->data = f->data[index]; p->len = len; p->pitch = (uint32_t)pitch;
        return 1;
    }
    p->owned = av_malloc(rows * rowbytes);
    if (!p->owned) return 0;
    for (size_t i = 0; i < rows; ++i)
        memcpy(p->owned + i * rowbytes, buffer->data + offset - i * pitch, rowbytes);
    p->data = p->owned; p->len = rows * rowbytes; p->pitch = (uint32_t)rowbytes;
    return 1;
}

static const AVFrameSideData *color_plane_side_data(const AVFrame *original, const AVFrame *f,
                                                    enum AVFrameSideDataType kind) {
    const AVFrameSideData *sd = original ? av_frame_get_side_data(original, kind) : NULL;
    return sd || original == f ? sd : av_frame_get_side_data(f, kind);
}

/* original is the pre-hardware-transfer frame. Unsupported or malformed input
   returns zero so the caller can run its existing swscale/tonemap fallback. */
static int convert_hdr_planes(AVFrame *f, const AVFrame *original, int trc, int primaries,
                              int matrix, int range, uint8_t *output, int size) {
    if (!f || !output || f->width <= 0 || f->height <= 0 || f->width > 8192 || f->height > 8192 ||
        (uint64_t)f->width * (uint64_t)f->height > 16777216 || size <= 0 ||
        (uint64_t)size != (uint64_t)f->width * (uint64_t)f->height * 4) return 0;
    if ((trc != AVCOL_TRC_SMPTE2084 && trc != AVCOL_TRC_ARIB_STD_B67) ||
        (primaries != AVCOL_PRI_BT709 && primaries != AVCOL_PRI_BT2020) ||
        (matrix != AVCOL_SPC_BT709 && matrix != AVCOL_SPC_BT2020_NCL) ||
        (range != AVCOL_RANGE_MPEG && range != AVCOL_RANGE_JPEG)) return 0;
    int layout;
    if (f->format == AV_PIX_FMT_P010LE) layout = 0;
    else if (f->format == AV_PIX_FMT_YUV420P10LE) layout = 1;
    else if (f->format == AV_PIX_FMT_P012LE) layout = 2;
    else if (f->format == AV_PIX_FMT_YUV420P12LE) layout = 3;
    else return 0;

    double min_nits = 0.005, max_nits = 1000.0;
    const AVFrameSideData *sd = color_plane_side_data(original, f, AV_FRAME_DATA_MASTERING_DISPLAY_METADATA);
    if (sd) {
        if (!sd->data || sd->size < sizeof(AVMasteringDisplayMetadata)) return 0;
        const AVMasteringDisplayMetadata *m = (const AVMasteringDisplayMetadata *)sd->data;
        if (m->has_luminance) {
            if (m->min_luminance.den <= 0 || m->max_luminance.den <= 0) return 0;
            min_nits = (double)m->min_luminance.num / m->min_luminance.den;
            max_nits = (double)m->max_luminance.num / m->max_luminance.den;
            if (!isfinite(min_nits) || !isfinite(max_nits) || min_nits < 0.0 || min_nits > 10.0 ||
                max_nits < 100.0 || max_nits > 10000.0 || min_nits >= 100.0) return 0;
        }
    }
    sd = color_plane_side_data(original, f, AV_FRAME_DATA_CONTENT_LIGHT_LEVEL);
    if (sd) {
        if (!sd->data || sd->size < sizeof(AVContentLightMetadata)) return 0;
        const AVContentLightMetadata *c = (const AVContentLightMetadata *)sd->data;
        if (c->MaxCLL) {
            if (c->MaxCLL < 100 || c->MaxCLL > 10000) return 0;
            if ((double)c->MaxCLL < max_nits) max_nits = (double)c->MaxCLL;
        }
    }
    size_t w = (size_t)f->width, h = (size_t)f->height;
    size_t cw = (w + 1) / 2, ch = (h + 1) / 2;
    int planar = layout & 1;
    ColorPlane planes[3] = {{0}};
    int ok = color_plane_read(f, 0, h, w * 2, output, (size_t)size, &planes[0]) &&
             color_plane_read(f, 1, ch, cw * (planar ? 2 : 4), output, (size_t)size, &planes[1]) &&
             (!planar || color_plane_read(f, 2, ch, cw * 2, output, (size_t)size, &planes[2]));
    if (ok) ok = redux_color_convert_frame(planes[0].data, planes[0].len, planes[1].data, planes[1].len,
        planes[2].data, planes[2].len, output, (size_t)size, (uint32_t)w, (uint32_t)h,
        planes[0].pitch, planes[1].pitch, planes[2].pitch, (uint32_t)layout, (uint32_t)trc,
        (uint32_t)primaries, (uint32_t)matrix, range == AVCOL_RANGE_MPEG ? 1u : 0u,
        min_nits, max_nits, 100.0, 1) == 1;
    for (int i = 0; i < 3; ++i) av_free(planes[i].owned);
    return ok;
}
#endif
