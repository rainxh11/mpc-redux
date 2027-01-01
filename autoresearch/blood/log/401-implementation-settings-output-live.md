# 401 · Complete playback consumption of the validated Blood audio, renderer, decoder and timeline settings.

Part of experimental candidate 001. Depends on 392 and 396 finished. Output and effective bridge handoffs, 395 profile in tree..

## Exclusive ownership

crates/blood-ui/src/{engine.rs,pipeline.rs,playback.rs,mixer.rs,surface.rs,shaders.rs,stills.rs,encoded.rs,commands.rs,host.rs,settings_output_tests.rs,settings.rs,settings_tests.rs} and blood/{settings_output*.blood,settings_timeline*.blood}. No other files.

## Verification

Both engine::playback::settings_output_tests passed in the 711-test software run with real startup and player state. Display consumption is tracked under 406. See .cache/blood-full-c.log.
