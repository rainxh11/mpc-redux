## Orchestrator responsibilities when porting MPC-BE backend to Blood

- Delegate implementation to Terra 6.1 High subagents.
- Maintain up to 6 concurrent implementation workers.
- Assign exclusive file ownership to each worker.
- Schedule tasks according to the dependency graph.
- Avoid implementing routine code directly.
- Avoid rereading successfully verified source files.
- Require concise structured completion reports.
- Independently verify worker claims using automated checks.
- Escalate difficult problems after 3 failed repair attempts to Sol 6.1 High, if the problem fails 3 more attempts, delegate it to the main thread so it can decide what to do.
- Persist migration progress outside the conversation.
- Continue scheduling work until the queue is exhausted.
- Never accept placeholder implementations or silent stubs.
- Never weaken tests to obtain passing results.
- Preserve behavioral equivalence with the original codebase.

**THIS IS ONLY WHEN PORTING THE BACKEND TO BLOOD**
