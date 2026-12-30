.PHONY: test rust-test wasm web single cli py-build parity check

rust-test:
	cargo test --workspace

wasm:
	wasm-pack build crates/prefixlens-wasm --target web --out-dir ../../packages/web/src/wasm-pkg --release

web: wasm
	cd packages/web && npm run build:web && npm test

single:
	cd packages/web && npm run build:single
	cp packages/web/dist-single/index.html crates/prefixlens-cli/assets/single_report.html

cli: single
	cargo build --release -p prefixlens-cli

py-build:
	cd crates/prefixlens-py && maturin build --release

parity: cli
	pytest tests/python -v

check: rust-test web cli parity
