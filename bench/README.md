# Loopback benchmarks

[English](README.md) · [简体中文](README_zh.md) · [Huacaya](../README.md)

This benchmark compares a Rig 0.47.2 application using Compio and Cyper with one using single-threaded Tokio and Reqwest. It also exercises Cyper directly and through the adapter with per-read timeouts. Each backend is built separately to isolate Cargo features.

## Reproduce

Run on Linux from the workspace root. Install the [build prerequisites](../CONTRIBUTING.md) and Python 3.12 or later. The server uses only the standard library and binds to loopback. No provider account is needed.

```bash
/bin/bash bench/compare.sh --rounds 8 --count 800 --concurrency 16 --output /tmp/huacaya-bench.json
```

Run the benchmark after any other compilation and inference tasks finish. Check the `runtime` field in the output. Compio can select `Poll` in an environment that restricts io_uring.

## Cyper Git baseline on January 1, 2027

The [new run](results-cyper-master.json) used Cyper `a17af9e`, Compio `0.20.0-beta.2` on `IoUring` and Rig 0.47.2. The [verification record](../docs/cyper-master-linux.json) identifies the workspace revision and lockfile. Both release clients ran after other builds and inference finished. The eight rounds included 53,520 loopback HTTP requests. Each column gives the median of eight per-round statistics with concurrency 16, 32 warmups and 800 measured operations.

| Stream client | First chunk P50 / P99 (µs) | Completion P50 / P99 (µs) | CPU time (ms) | RSS (KiB) |
| --- | ---: | ---: | ---: | ---: |
| Compio + rig-cyper | 300 / 528.5 | 9,575.5 / 10,468 | 53.165 | 7,894 |
| Tokio + rig-reqwest | 243 / 430.5 | 9,530 / 10,436.5 | 45.626 | 14,750 |
| Compio + Cyper | 251.5 / 428.5 | 9,562 / 10,377.5 | 52.5745 | 7,566 |
| Compio + rig-cyper, 5 s I/O | 336.5 / 571.5 | 9,569 / 10,481 | 64.8035 | 8,150 |

The two-tool agent completed in 3,638 µs at P50 and 4,650 µs at P99 on Compio. The corresponding Tokio figures were 3,882 µs and 4,642 µs. Both clients cancelled 128 streams each. No cancelled socket remained open at the 250 ms check. These workloads measure complete client configurations on loopback. They cannot isolate the effect of the pool timer or predict provider latency.

## Historical results from December 31, 2026

The earlier baseline used Cyper 0.9.0 and Compio 0.19.2. The [64 per-round records](results-huacaya.json) include 53,520 HTTP requests across warmup, measurement and cancellation checks. The machine ran Manjaro Linux 6.18.68-1-MANJARO on an Intel Core i7-1165G7, with Rust 1.100.0 and Python 3.14.10. Compio used `IoUring`.

Each timing row summarizes eight runs with concurrency 16, 32 warmups and 800 measured operations per run. Each column is the median of the eight per-run statistics, including the P99 columns.

| Stream client | First chunk P50 / P99 (µs) | Completion P50 / P99 (µs) | CPU time (ms) | RSS (KiB) |
| --- | ---: | ---: | ---: | ---: |
| Compio + rig-cyper | 289 / 1,339 | 9,579 / 13,014.5 | 62.013 | 8,290 |
| Tokio + rig-reqwest | 237.5 / 498 | 9,494.5 / 10,256 | 41.4905 | 14,774 |
| Compio + Cyper directly | 250 / 1,428.5 | 9,428 / 13,998.5 | 60.739 | 7,718 |
| Compio + rig-cyper, 5 s I/O timeout | 340.5 / 638.5 | 9,628 / 10,621.5 | 69.3255 | 8,476 |

| Two-turn agent, two tools | Completion P50 / P99 (µs) | CPU time (ms) | RSS (KiB) |
| --- | ---: | ---: | ---: |
| Compio + rig-cyper | 4,378.5 / 5,859.5 | 236.2195 | 19,726 |
| Tokio + rig-reqwest | 4,418 / 8,611 | 243.647 | 25,998 |

In this run, rig-cyper used less resident memory and took longer to deliver the first chunk. The two agent medians differed by 39.5 µs. These are observations of complete client configurations. The HTTP library and executor both change, and a local Python server cannot predict cloud time to first token.

## What each workload measures

- **Streaming.** The [server](run.py) receives 512 bytes and returns eight 256-byte chunks. It writes the first immediately, then targets 1 ms between chunks. The [client](src/lib.rs) measures from request construction to the first non-empty transport chunk and verifies the total response size.
- **Tools.** A Rig agent sends two model requests. In between, it executes `add` and `multiply`. The server checks both call IDs and the results `13` and `42` before answering.
- **Cancellation.** Both adapters opened 16 streams per round and dropped them after the first chunk. After 250 ms, the server reported zero remaining cancelled connections in every round. Each adapter cancelled 128 streams in total and successfully issued the next request.
- **Resources.** CPU time uses the Linux process clock. RSS and peak RSS are from `/proc/self/status` on the client. Server resources are excluded.

Requests use plain HTTP/1.1. See the separate [HTTPS and connection pool checks](../docs/README.md#idle-connections). Historical samples are retained for the [initial run](results-linux.json), [standalone rerun](results-standalone.json) and [run overlapping a build](results-validation.json). They are excluded from the tables above.
