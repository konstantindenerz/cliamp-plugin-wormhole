.PHONY: build test check install

CLIAMP ?= cliamp

build:
	$(CLIAMP) plugins build .

test:
	cargo fmt --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked

check: test build
	$(CLIAMP) plugins check wormhole.wasm
	$(CLIAMP) plugins test wormhole.wasm

install: check
	$(CLIAMP) plugins install ./wormhole.wasm
