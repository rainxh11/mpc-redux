// Presence alone is enough to require the Dolby Vision fallback: malformed or
// unparsed side data must not be treated as ordinary HDR10.
int32_t redux_codec_dovi_signalled(const AVFrame *original, const AVFrame *downloaded,
        const AVPacketSideData *stream_data, int stream_count,
        const AVPacketSideData *codec_data, int codec_count) {
    const AVFrame *frames[2] = {original, downloaded};
    for (int i = 0; i < 2; ++i) {
        if (frames[i] && (av_frame_get_side_data(frames[i], AV_FRAME_DATA_DOVI_RPU_BUFFER) ||
                          av_frame_get_side_data(frames[i], AV_FRAME_DATA_DOVI_METADATA))) return 1;
    }
    if (stream_data && stream_count > 0 && av_packet_side_data_get(stream_data, stream_count, AV_PKT_DATA_DOVI_CONF)) return 1;
    if (codec_data && codec_count > 0 && av_packet_side_data_get(codec_data, codec_count, AV_PKT_DATA_DOVI_CONF)) return 1;
    return 0;
}
static AVFrame *raw_video_frame(Decode *d) {
    if (!d || d->output_kind != 1 || !d->frame) return NULL;
    return d->frame->format == AV_PIX_FMT_D3D11 ? d->software_frame : d->frame;
}
static int raw_video_format(AVFrame *f) {
    switch (f->format) {
    case AV_PIX_FMT_YUV420P: case AV_PIX_FMT_YUV422P: case AV_PIX_FMT_YUV444P:
    case AV_PIX_FMT_YUVJ420P: case AV_PIX_FMT_YUVJ422P: case AV_PIX_FMT_YUVJ444P:
    case AV_PIX_FMT_YUV420P9LE: case AV_PIX_FMT_YUV422P9LE: case AV_PIX_FMT_YUV444P9LE:
    case AV_PIX_FMT_YUV420P10LE: case AV_PIX_FMT_YUV422P10LE: case AV_PIX_FMT_YUV444P10LE:
    case AV_PIX_FMT_YUV420P12LE: case AV_PIX_FMT_YUV422P12LE: case AV_PIX_FMT_YUV444P12LE:
    case AV_PIX_FMT_YUV420P14LE: case AV_PIX_FMT_YUV422P14LE: case AV_PIX_FMT_YUV444P14LE:
    case AV_PIX_FMT_YUV420P16LE: case AV_PIX_FMT_YUV422P16LE: case AV_PIX_FMT_YUV444P16LE:
    case AV_PIX_FMT_NV12: case AV_PIX_FMT_P010LE: case AV_PIX_FMT_P012LE: case AV_PIX_FMT_P016LE:
    case AV_PIX_FMT_P210LE: case AV_PIX_FMT_P212LE: case AV_PIX_FMT_P216LE:
    case AV_PIX_FMT_P410LE: case AV_PIX_FMT_P412LE: case AV_PIX_FMT_P416LE: return 1;
    default: return 0;
    }
}
uint64_t redux_codec_raw_name(uint64_t h) {
    AVFrame *f = raw_video_frame(ctx(h));
    return f && raw_video_format(f) ? (uint64_t)(uintptr_t)av_get_pix_fmt_name(f->format) : 0;
}
/* metadata array is fixed-size and initialized even for absent side data */
int32_t redux_codec_raw_info(uint64_t h, int64_t *v, size_t n) {
    Decode *d = ctx(h); AVFrame *f = raw_video_frame(d);
    if (!f || !v || n != 42 || !raw_video_format(f) || f->width <= 0 || f->height <= 0 ||
        f->width > 8192 || f->height > 8192 || (int64_t)f->width * f->height > 16777216) return 0;
    const AVPixFmtDescriptor *desc = av_pix_fmt_desc_get(f->format);
    if (!desc) return 0;
    memset(v, 0, n * sizeof(*v));
    v[0]=f->width; v[1]=f->height; v[2]=desc->comp[0].depth;
    v[3]=redux_decoder_color_value(d->frame->color_range, d->codec[0]->color_range, AVCOL_RANGE_UNSPECIFIED);
    if (v[3] == AVCOL_RANGE_UNSPECIFIED && (f->format == AV_PIX_FMT_YUVJ420P || f->format == AV_PIX_FMT_YUVJ422P || f->format == AV_PIX_FMT_YUVJ444P)) v[3] = AVCOL_RANGE_JPEG;
    v[4]=redux_decoder_color_value(d->frame->colorspace, d->codec[0]->colorspace, AVCOL_SPC_UNSPECIFIED);
    v[5]=redux_decoder_color_value(d->frame->color_trc, d->codec[0]->color_trc, AVCOL_TRC_UNSPECIFIED);
    v[6]=redux_decoder_color_value(d->frame->color_primaries, d->codec[0]->color_primaries, AVCOL_PRI_UNSPECIFIED);
    v[7]=d->timestamp; v[8]=redux_codec_info(h,22); v[9]=d->video_pts_known;
    v[10]=!!(d->frame->flags & AV_FRAME_FLAG_INTERLACED); v[11]=!!(d->frame->flags & AV_FRAME_FLAG_TOP_FIELD_FIRST);
    v[12]=d->frame->format == AV_PIX_FMT_D3D11;
    v[13]=av_pix_fmt_count_planes(f->format);
    const AVFrameSideData *sd=color_plane_side_data(d->frame, f, AV_FRAME_DATA_MASTERING_DISPLAY_METADATA);
    if (sd && sd->data && sd->size >= sizeof(AVMasteringDisplayMetadata)) {
        const AVMasteringDisplayMetadata *m=(const AVMasteringDisplayMetadata*)sd->data;
        v[14]=1; v[15]=m->has_primaries; v[16]=m->has_luminance;
        int k=17;
        for (int i=0;i<3;i++) for (int j=0;j<2;j++) { v[k++]=m->display_primaries[i][j].num; v[k++]=m->display_primaries[i][j].den; }
        for (int j=0;j<2;j++) { v[k++]=m->white_point[j].num; v[k++]=m->white_point[j].den; }
        v[k++]=m->min_luminance.num; v[k++]=m->min_luminance.den;
        v[k++]=m->max_luminance.num; v[k++]=m->max_luminance.den;
    }
    sd=color_plane_side_data(d->frame, f, AV_FRAME_DATA_CONTENT_LIGHT_LEVEL);
    if (sd && sd->data && sd->size >= sizeof(AVContentLightMetadata)) {
        const AVContentLightMetadata *c=(const AVContentLightMetadata*)sd->data;
        v[37]=1; v[38]=c->MaxCLL; v[39]=c->MaxFALL;
    }
    const AVCodecParameters *params = d->format->streams[d->stream[0]]->codecpar;
    v[41]=redux_codec_dovi_signalled(d->frame, f, params->coded_side_data, params->nb_coded_side_data,
        d->codec[0]->coded_side_data, d->codec[0]->nb_coded_side_data);
    v[40]=redux_decoder_color_value(d->frame->chroma_location, d->codec[0]->chroma_sample_location, AVCHROMA_LOC_UNSPECIFIED);
    return 1;
}
int64_t redux_codec_raw_plane(uint64_t h, int32_t plane, int32_t key, uint8_t *out, size_t capacity) {
    AVFrame *f=raw_video_frame(ctx(h));
    if (!f || !raw_video_format(f) || f->width <= 0 || f->height <= 0 || f->width > 8192 || f->height > 8192 ||
        (int64_t)f->width*f->height > 16777216 || plane < 0 || plane >= av_pix_fmt_count_planes(f->format)) return -1;
    const AVPixFmtDescriptor *desc=av_pix_fmt_desc_get(f->format);
    int rowbytes=av_image_get_linesize(f->format, f->width, plane);
    int rows=plane == 0 ? f->height : AV_CEIL_RSHIFT(f->height, desc->log2_chroma_h);
    if (rowbytes <= 0 || rows <= 0 || (int64_t)rowbytes*rows > 134217728) return -1;
    if (key == 0) return rowbytes;
    if (key == 1) return rows;
    if (key != 2 || !out || capacity != (size_t)rowbytes*rows) return -1;
    AVBufferRef *buf=av_frame_get_plane_buffer(f,plane);
    if (!buf || !redux_color_plane_valid((uint64_t)(uintptr_t)buf->data,buf->size,
        (uint64_t)(uintptr_t)f->data[plane],f->linesize[plane],rows,rowbytes,(uint64_t)(uintptr_t)out,capacity)) return -1;
    for (int i=0;i<rows;i++) memcpy(out+(size_t)i*rowbytes, f->data[plane]+(ptrdiff_t)i*f->linesize[plane], rowbytes);
    return (int64_t)capacity;
}
