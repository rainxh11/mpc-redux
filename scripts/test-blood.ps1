# Execute one area of the experimental backend acceptance check.
# Run in its own pwsh process. Each area gets a fresh private profile.
param(
    [Parameter(Mandatory)]
    [ValidateSet('transport','playlist','subtitles','audio','video','settings','decode','link','player','legacy')]
    [string]$Area,
    [ValidateRange(1,32)][int]$Jobs = 4
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$dir = (New-Item -ItemType Directory -Force ".cache/blood-eval/$Area").FullName
$env:MPC_REDUX_CONFIG_DIR = Join-Path $dir ([guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $env:MPC_REDUX_CONFIG_DIR | Out-Null
$env:RUSTC_WRAPPER = ''
$env:MPC_TEST_SECONDARY = '1'

function Invoke-Check([string]$Name, [string]$Tool, [string[]]$Arguments) {
    $log = Join-Path $dir "$Name.log"
    & $Tool @Arguments *> $log
    if ($LASTEXITCODE -ne 0) {
        Get-Content -LiteralPath $log -Tail 30 | Out-Host
        throw "$Name failed. See $log"
    }
    Write-Host "Passed $Name ($log)"
    Get-Content -LiteralPath $log
}

function Assert-TestSuite([string[]]$Listed, [string[]]$Run, [string[]]$Required) {
    $names = @($Listed | ForEach-Object {
        if ($_ -cmatch '^(.+): test$') { $Matches[1] }
    })
    $listSummary = @($Listed | Where-Object { $_ -cmatch '^\d+ tests?, \d+ benchmarks?$' })
    if ($listSummary.Count -ne 1 -or $listSummary[0] -cnotmatch '^(\d+) tests?, 0 benchmarks?$' -or
        $names.Count -eq 0 -or [int]$Matches[1] -ne $names.Count) {
        throw 'Invalid or empty libtest list'
    }
    $unique = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($test in $names) {
        if (!$unique.Add($test)) { throw "Duplicate listed test $test" }
    }
    foreach ($test in $Required) {
        if (!$unique.Contains($test)) { throw "Missing required test $test" }
    }
    # Native code and children may write inside a libtest progress line. The final
    # suite summary, unlike progress lines, gives an authoritative execution count.
    $summaries = @($Run | Where-Object { $_ -cmatch '^test result: ' })
    if ($summaries.Count -eq 0 -or $summaries[-1] -cnotmatch '^test result: ok\. (\d+) passed; 0 failed; 0 ignored; \d+ measured; \d+ filtered out;') {
        throw 'Missing successful libtest suite summary'
    }
    if ([int]$Matches[1] -ne $names.Count) {
        throw "Executed test count does not match the $($names.Count) listed tests"
    }
}

function ConvertTo-TestFilters([string[]]$Modules) {
    $Modules | ForEach-Object { if ($_.EndsWith('_') -or $_.Contains('::')) { $_ } else { "$($_)::" } }
}

function Test-Backend([string[]]$Modules, [string[]]$Required, [switch]$Hardware) {
    $env:REDUX_D3D11VA = $env:REDUX_EXPECT_D3D11VA = if ($Hardware) { '1' } else { '0' }
    $name = if ($Hardware) { 'accelerated' } else { 'software' }
    $arguments = @('test','--locked','-j',$Jobs,'-p','mpc-blood-ui','--features','backend','--lib','--')
    $arguments += ConvertTo-TestFilters $Modules
    $arguments += '--format','pretty','--include-ignored','--test-threads=1'
    $listed = @(Invoke-Check "$name-list" cargo ($arguments + '--list'))
    $lines = @(Invoke-Check $name cargo $arguments)
    Assert-TestSuite $listed $lines $Required
}

if ($Area -eq 'legacy') {
    $lines = Invoke-Check workspace cargo @('test','--workspace','--locked','-j',$Jobs,'--lib','--tests','--','--format','pretty')
    if (!($lines -match '^test result: ok\. [1-9]\d* passed; 0 failed;')) { throw 'Missing workspace tests' }
    Invoke-Check native pwsh @('-NoProfile','-File','scripts/build.ps1','-Jobs',$Jobs) | Out-Null
    $info = (Get-Item -LiteralPath target/player/MPC-REDUX.exe).VersionInfo
    if ($info.ProductName -ne 'MPC-REDUX') { throw 'Default player has incorrect resources' }
    return
}

if (!$env:REDUX_FFMPEG) { $env:REDUX_FFMPEG = & "$PSScriptRoot/blood-codecs.ps1" }
$ffmpegBin = Join-Path $env:REDUX_FFMPEG 'bin'
$ffmpeg = Join-Path $ffmpegBin 'ffmpeg.exe'
$ffprobe = Join-Path $ffmpegBin 'ffprobe.exe'
foreach ($binary in @($ffmpeg, $ffprobe)) {
    if (!(Test-Path -LiteralPath $binary -PathType Leaf)) { throw "Missing pinned executable $binary" }
    & $binary -version *> $null
    if ($LASTEXITCODE -ne 0) { throw "Cannot execute pinned executable $binary" }
}
$env:PATH = "$ffmpegBin;$env:PATH"
$env:REDUX_TEST_FFMPEG = (Resolve-Path -LiteralPath $ffmpeg).ProviderPath
$env:REDUX_TEST_FFPROBE = (Resolve-Path -LiteralPath $ffprobe).ProviderPath
$env:REDUX_BLOOD_INPUTS = & "$PSScriptRoot/blood-digest.ps1"
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = ''
switch ($Area) {
    transport {
        Test-Backend @('transport','commands','tracks','disc','input','window','frame_step','dvd_title_palette','pipeline','play_clock') @(
            'transport::tests::generation_clock_and_discontinuities_cross_the_abi',
            'commands::tests::after_playback_selects_two_groups_and_clears_one_shot',
            'frame_step::tests::generated_files_have_real_neighbor_timestamps',
            'pipeline::buffer_filter::tests::repeated_serial_wakes_and_discards_a_blocked_old_generation',
            'play_clock::tests::jitter_slew_and_no_backward_correction',
            'tracks::disc_tests::disc_title_chapter_ids_and_title_clock_use_real_blood',
            'window::tests::placement_and_tray_respect_negative_monitors',
            'window::display::tests::synthetic_modes_select_frequency_and_preserve_geometry',
            'window::display::tests::switching_and_restore_keep_saved_state_on_failed_or_unsafe_restore')
    }
    playlist {
        Test-Backend @('playlist','library','opening','sidecar','languages','drive_through','program') @(
            'playlist::tests::blood_records_round_trip_into_playlist_reader',
            'drive_through::tests::local_copy_is_exact_and_does_not_overwrite_or_alias_input',
            'playlist::tests::blood_permutations_match_stable_reference_and_keep_every_item',
            'playlist::persistence::tests::unicode_tabs_attachments_and_playing_id_roundtrip_without_opening_sources',
            'library::copy_udp_tests::abi_udp_keep_preserves_datagrams_and_existing_destination')
    }
    subtitles {
        Test-Backend @('subtitles','vobsub','xsub','broadcast','caption_text','ass_span','embedded_fonts','sub_archive') @(
            'subtitles::tests::ass_timed_motion_fades_scale_and_clips_render_pixels',
            'subtitles::tests::broadcast_streams_use_selection_timing_overlay_and_seek',
            'embedded_fonts::tests::synthetic_fonts_register_and_unload',
            'sub_archive::tests::real_archive_member_is_bounded_and_checked',
            'subtitles::tests::pgs_forced_palette_update_and_clear',
            'subtitles::export_tests::export_abi_persists_after_saved_and_handles_real_files',
            'subtitles::bitmap_tests::external_vobsub_export_preserves_tracks_and_rejects_stale_or_partial_pairs')
    }
    audio {
        Test-Backend @('audio','audio_tags','mixer','audio_dither','bitstream','decode::tests::multichannel_impulses_use_blood_and_unknown_layout_uses_swr') @(
            'audio::audio_output::event_tests::default_silent_event_driven_render_and_reset',
            'audio::audio_output::wasapi::polling_tests::default_silent_polling_stream_drains',
            'decode::tests::multichannel_impulses_use_blood_and_unknown_layout_uses_swr')
    }
    video {
        Test-Backend @('video','framing','shaders','stills','compositor','color_convert','flic_decode') @(
            'video::deinterlace_tests::field_order_and_bob_second_field',
            'color_convert::tests::hevc_12bit_decode_uses_blood_planes_and_matches_unpacked_reference',
            'flic_decode::tests::native_flic_open_seek_end_and_fallback_match_ffmpeg',
            'shaders::shader_gpu::stock_tests::stock_sharpen_color_and_explicit_user_shader_readback',
            'stills::compositor_stills_tests::preview_uses_same_caption_pixels_as_snapshot_when_unscaled')
    }
    settings {
        Test-Backend @('settings','filters','devices','dvb','dvb_live','endpoints','capture_ui') @(
            'settings::tests::interface_catalog_defaults_bounds_and_reload',
            'settings::tests::native_alias_defaults_and_legacy_bounds_roundtrip',
            'dvb_live::tests::fragmented_packets_emit_station_and_now_next',
            'filters::tests::individual_pin_formats_belong_to_the_selected_source_stream',
            'devices::tests::local_catalogue_reads_real_service_and_rejects_invalid_files',
            'devices::capture_controls_tests::controls_change_real_source_destination_and_container_without_overwriting')
    }
    decode {
        $required = @('decode::index_tests::blood_packet_decode_matches_libavformat',
            'decode::index_tests::cdxa_strided_avio_reads_and_seeks_past_4096_sectors',
            'decode::tests::joined_ranges_match_vob_decode_and_seek',
            'decode::ape_reader_tests::independent_frames_and_crc_are_checked_before_direct_ape_playback',
            'decode::audio_reader_tests::native_m2ts_lpcm_preserves_channel_order_and_pcm',
            'decode::recovery_tests::software_handover_preserves_delayed_video_and_audio',
            'decode::hls_media_tests::local_hls_nonzero_start_uses_selected_timeline',
            'decode::tests::h264_video_hardware_and_confirmed_keyframes')
        Test-Backend @('decode','demux_','mux_','remux','splitters','cdxa','cdda','cd_image','icy','icy_station','container','probe','splitter_api','reader_http','read_cache','hls','flac_reader_tests','resampled_seek_tests') ($required + @(
            'resampled_seek_tests::resampled_flac_seek_matches_reference_and_restarts',
            'flac_reader_tests::variable_block_index_and_exact_sample_seeks_match_ffmpeg',
            'reader_http::net::tests::actual_http_range_cache_detects_changed_validator_and_length',
            'reader_http::net::tests::decoder_opens_real_http_media_and_seeks_with_matching_pcm',
            'demux_mp4::mp4_seek_tests::indexed_mp4_aac_seek_reconstructs_decoder_and_resampler_history'))
        Test-Backend @('decode','color_convert','flic_decode') $required -Hardware
    }
    link {
        $out = Join-Path $dir 'archive'
        $status = Invoke-Check compiler pwsh @('-NoProfile','-File','scripts/blood-static.ps1','-Verify','-Out',$out)
        if (!($status -match 'executed=[1-9]\d* passed=[1-9]\d* failed=0 skipped=0 refused=0')) {
            throw 'Expected an executed native Blood test suite with no skipped tests'
        }
        $symbols = Invoke-Check symbols llvm-nm.exe @('--defined-only','--extern-only',"$out/redux_blood.lib")
        foreach ($export in 'blood_last_trap_code','redux_decode_open_indexed','redux_graph_video','redux_graph_start','redux_picture_mpeg_clock','redux_mixer_downmix') {
            if (!($symbols -cmatch " T $export$")) { throw "Missing static symbol $export" }
        }
        Invoke-Check release pwsh @('-NoProfile','-File','scripts/build.ps1','-Backend','Blood','-Jobs',$Jobs) | Out-Null
        $imports = Invoke-Check imports llvm-readobj.exe @('--coff-imports','target/player-blood/MPC-REDUX-Blood.exe')
        if (!($imports -match 'Name: avcodec-\d+\.dll') -or ($imports -match 'Name: .*(blood|redux|mpc-be).*\.dll')) {
            throw 'Unexpected imports in the staged Blood player'
        }
    }
    player {
        Test-Backend @('engine','host') @(
            'engine::tests::player_lifecycle_with_real_decode_and_silent_output',
            'engine::tests::embedded_media::fonts_and_overlaps_follow_the_active_container',
            'engine::tests::hls_playback::player_opens_at_hls_start_and_user_seek_overrides_it',
            'engine::tests::reopen::track_selection_reopen_across_processes')
        Invoke-Check release pwsh @('-NoProfile','-File','scripts/build.ps1','-Backend','Blood','-Jobs',$Jobs) | Out-Null
        $cli = Invoke-Check cli python @('-B','scripts/blood-cli-test.py')
        if (!($cli -match '^Verified staged copy, MKV/DSM/WAVE remux')) {
            throw 'The release executable did not verify copy and remux operations'
        }
        $result = Invoke-Check secondary python @('-B','scripts/blood-smoke.py')
        if (!($result -match '^Secondary display ') -or !($result -match 'Verified red and blue markers') `
            -or !($result -match 'Verified DVD menu highlight')) {
            throw 'The release smoke test did not verify playback on a secondary monitor'
        }
    }
}
