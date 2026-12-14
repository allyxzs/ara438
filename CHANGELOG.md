# Changelog

## 0.1.0 — 2026-12-14

- Primeira versão do ARA 438 — Sonda, sonda local de consultas SQL a
  partir de logs e saídas de `EXPLAIN`, em Rust sem crates externas.
- N+1 provável por forma repetida, varreduras completas (`Seq Scan` /
  tipo `ALL`), ordenações caras (`filesort`, `Sort`, tabela
  temporária), consultas lentas e índices sugeridos de
  `WHERE`/`JOIN`/`ORDER BY` — sem conectar em banco nem executar SQL.
- CLI `demo`/`scan`/`serve`/`grafico`/`help` e API JSON em
  `127.0.0.1:4380` (200/400/404/405).
- Torre de perfuração sobre camadas geológicas com profundidades,
  broca que desce, caixa de testemunho etiquetada e gráfico de
  profundidade das formas.
- Exemplo embutido determinístico (log fictício de uma loja), gráfico
  SVG gerado pelo código e testes de núcleo, API e gráfico.
