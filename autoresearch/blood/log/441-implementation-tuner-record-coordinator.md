# 441 · Develop scheduler orchestration for live recording based on the existing Blood schedule state and .cache/blood-tuner-service-capture/interface.md.

Part of experimental candidate 001. Depends on 438 provides validated BroadcastIdentity. 439 has published its proposed stream contract and owns the live adapter. Integrate only after 439 is ready..

## Exclusive ownership

crates/blood-ui/src/{devices.rs,tuner_schedule*.rs}, blood/{tuner_schedule*.blood,tuner_runtime*.blood}. No tuner_live, tuner_graph, tuner_sink, tuner_record*, tuner_service*, codecs, or frontend changes. No new integrated calls to missing modules.

## Verification

Worker report received. Independent verification pending.
