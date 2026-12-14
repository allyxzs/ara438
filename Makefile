# ARA 438 — Sonda

.PHONY: build test demo serve grafico check clean

build:
	cargo build --release

test:
	cargo test

demo: build
	./bin/ara438 demo

serve: build
	./bin/ara438 serve

grafico: build
	./bin/ara438 grafico assets/grafico.svg

check: test grafico
	./bin/ara438 grafico /tmp/grafico-438.svg
	diff assets/grafico.svg /tmp/grafico-438.svg

clean:
	cargo clean
