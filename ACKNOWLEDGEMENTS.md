# Acknowledgements

[English](ACKNOWLEDGEMENTS.md) · [简体中文](ACKNOWLEDGEMENTS_zh.md) · [Huacaya](README.md)

Huacaya builds on work by the Rust async and AI communities. We especially thank the authors and maintainers of three projects.

| Project | What Huacaya uses |
| --- | --- |
| [Rig](https://github.com/0xPlaygrounds/rig) · [MIT](https://github.com/0xPlaygrounds/rig/blob/v0.47.2/LICENSE) | The Playgrounds team and Rig contributors provide the provider APIs, model protocols, agent loop, SSE decoders and `rig-http` contracts. Those contracts let an application provide its own transport. |
| [Cyper](https://github.com/compio-rs/cyper) · [MIT](https://github.com/compio-rs/cyper/blob/a17af9e983dab5676f63556d525411d10757f58f/LICENSE) | Berrysoft and the Cyper contributors provide the HTTP client, connection pooling and response streams that power `rig-cyper`. |
| [Compio](https://github.com/compio-rs/compio) · [MIT](https://github.com/compio-rs/compio/blob/v0.20.0-beta.2/LICENSE) | Berrysoft and the Compio contributors provide the executor, network I/O and timers that keep requests on the application’s runtime. |

## Transport and concurrency

- [Hyper](https://github.com/hyperium/hyper), [hyper-util](https://github.com/hyperium/hyper-util), [h2](https://github.com/hyperium/h2), [http](https://github.com/hyperium/http) and [Bytes](https://github.com/tokio-rs/bytes) provide the HTTP implementation, protocol types and byte buffers.
- [async-channel](https://github.com/smol-rs/async-channel) and [futures-rs](https://github.com/rust-lang/futures-rs) supply bounded queues, cancellation signals and stream adapters.
- [Rustls](https://github.com/rustls/rustls), [rustls-platform-verifier](https://github.com/rustls/rustls-platform-verifier) and [AWS-LC for Rust](https://github.com/aws/aws-lc-rs) support the default HTTPS configuration.

## Tests and measurements

- [Rig’s recorded responses](https://github.com/0xPlaygrounds/rig/tree/v0.47.2/crates/rig-cassette/fixtures/cassettes) let us replay text and parallel tool calls from OpenAI, Anthropic and Gemini. The optional [replay test](crates/rig-cyper/tests/recorded.rs) reads six fixtures from a separate checkout. Huacaya does not redistribute the recordings.
- [Tokio](https://github.com/tokio-rs/tokio), [Reqwest](https://github.com/seanmonstar/reqwest) and [rig-reqwest](https://github.com/0xPlaygrounds/rig/tree/v0.47.2/crates/rig-reqwest) provide the [comparison client](bench/src/bin/reqwest.rs). The adapter also uses libraries that depend on Tokio.
- The optional [local inference test](scripts/local_model.py) runs an existing [GPT-2](https://huggingface.co/openai-community/gpt2) snapshot with [PyTorch](https://github.com/pytorch/pytorch) and [Transformers](https://github.com/huggingface/transformers), served by [Hypercorn](https://github.com/pgjones/hypercorn) and [hyper-h2](https://github.com/python-hyper/h2). The repository contains no model weights.

## Attribution and licenses

Alpaca Herd maintains Huacaya independently. The [MIT license](LICENSE) covers Huacaya’s code and documentation. Third-party software, model weights and recordings retain their own licenses and terms. The [workspace lockfile](Cargo.lock) records resolved Rust dependencies, including development tools. Use `cargo tree --locked -p rig-cyper -e normal` to inspect the default library's runtime dependency graph.
