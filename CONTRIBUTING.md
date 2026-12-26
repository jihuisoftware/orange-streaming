# Contributing to Orange Streaming

Use English for new code, identifiers, comments, test names, developer documentation, and commit messages. Keep user-facing copy consistent with the language of the surface being changed. Chinese interface text, speech and dialogue fixtures, and operator instructions are intentional. Preserve existing file formats, public keys, and compatibility with saved rooms.

## Local development

Run these commands from the Rust workspace root.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

Some integration tests require packaged workers and explicitly configured test inputs. The regular suite reports them as ignored. See [the roadmap](docs/roadmap.md), [scene behavior](docs/scenes.md), and [the release checklist](docs/release-status.md) for the relevant workflows.

## Recording a result

In [the progress log](docs/progress.md), identify the source revision, platform, input, expected result and observed result. Distinguish loopback receivers, hosted builds and on-device tests. List missing checks explicitly. Publish only sanitized measurements in [the evidence directory](docs/evidence/). Keep recordings, profile databases, channel credentials and viewer content out of Git.
