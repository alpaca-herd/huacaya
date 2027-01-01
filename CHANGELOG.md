# Changelog

[English](CHANGELOG.md) · [简体中文](CHANGELOG_zh.md) · [Project overview](README.md)

## Unreleased

### Added

- [`rig-compio-tools`](crates/rig-compio-tools/) keeps `!Send` tool futures on their owning Compio thread. The [ReadLink demo](examples/read-link/) uses a real loopback GET and checks cancellation, cache identity and foreign-thread callers.
- The [`rig-cyper` adapter](crates/rig-cyper/) for Rig 0.47.2 and 0.48.0-rc.5, using Cyper 0.9.0 on Compio 0.19.2.
- Shared connection pools, bounded concurrency and queueing, per-read timeouts, cancellation and shutdown handling.
- HTTP/1.1 and HTTP/2 over Rustls, streaming bodies, multipart forms and version-specific error handling.
- [A local agent](crates/rig-cyper/examples/local_agent.rs), [a streaming CLI](crates/rig-cyper/examples/chat.rs), [compatibility probes](probes/README.md) and [reproducible loopback measurements](bench/README.md).

### Known limits

The pinned Cyper release checks for expired connections at checkout. The [upstream timer change](docs/README.md#idle-connections) was tested separately. Automatic redirects, HTTP/3 and WebSockets are outside the current transport's supported paths.
