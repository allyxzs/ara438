# ARA 438 — Sonda

![Demonstração do ARA 438 — Sonda: a torre de perfuração, a broca descendo pelas camadas geológicas e a caixa de testemunho](assets/demo.gif)

![Logo do ARA 438 — Sonda](assets/logo.svg)

**A consulta, sondada até o fundo**

Sonda local de consultas SQL em Rust, sem crates externas. A Sonda lê
**texto que já existe** — linhas de log e saídas de `EXPLAIN` — e aponta
os problemas clássicos de consulta: **N+1 provável**, **varredura
completa**, **ordenação cara** e **índices que faltam**. Ela **nunca
conecta em banco de dados, nunca executa SQL** e não faz nenhuma chamada
de rede: a interface web escuta só em `127.0.0.1:4380`.

## O que ela sonda

- **N+1 provável**: consultas são agrupadas pela *forma* (literais,
  números e `$1` viram `?`; `IN (?, ?, ?)` colapsa). A mesma forma
  repetida 5+ vezes acende o alerta — 10+ é severidade alta — com o
  tempo somado das repetições.
- **Varredura completa**: `Seq Scan` do PostgreSQL e tipo `ALL` na
  tabela do `EXPLAIN` do MySQL, com as linhas estimadas/examinadas.
  `Index Scan` também é reconhecido (nem tudo é rocha dura).
- **Ordenação cara**: `Using filesort`, nó `Sort` com suas linhas,
  `Using temporary` e `ORDER BY` sem `LIMIT`.
- **Consultas lentas**: durações lidas do log (`duration: … ms`,
  `took … ms`, slow log do MySQL com `# Query_time:`); 100 ms+ vira
  achado, 500 ms+ é alta.
- **Armadilhas clássicas**: `SELECT *`, `LIKE '%trecho%'` (índice comum
  não resolve), função aplicada à coluna no `WHERE` (`lower(email)`),
  `OFFSET` gigante e `UPDATE`/`DELETE`/`SELECT` sem `WHERE`.
- **Índices sugeridos** a partir das colunas de `WHERE`, `JOIN`
  (chave estrangeira presumida), `ORDER BY`/`GROUP BY` e do `Filter:` de
  um `Seq Scan` — compostos quando o padrão pede, de expressão quando há
  função na coluna, sem duplicar prefixo de outro índice e sem sugerir
  índice só da chave primária presumida (`id`).

Formatos lidos: linhas com `SELECT`/`INSERT`/`UPDATE`/`DELETE` (com
prefixos de log, consultas em várias linhas e duração quando houver) e
linhas de `EXPLAIN` do PostgreSQL (`Seq Scan`, `Index Scan`, `Sort`,
`Filter:`, `Rows Removed by Filter:`) e do MySQL (tabela com tipo
`ALL`, `Using filesort`, `Using temporary`).

## A torre de perfuração

A interface é um objeto único: um **canteiro de sondagem**. À esquerda, a
**folha de campo** recebe o log/EXPLAIN colado. No centro, a **torre de
perfuração** (derrick em SVG, polia, motor e haste) sobre as **camadas
geológicas horizontais etiquetadas por profundidade** — solo 0 m, areia
−180 m, argila −380 m, arenito −580 m, folhelho −780 m, calcário
−980 m — e a **broca desce** até a profundidade da amostra mais funda
(severidade maior, amostra mais funda). À direita, a **caixa de
testemunho** de madeira guarda cada achado como uma amostra cilíndrica
em faixas, com **etiqueta** de profundidade, severidade, tipo e linha, e
as **fichas de índices sugeridos** com o `CREATE INDEX` pronto para
avaliar. Abaixo da torre, o **gráfico de profundidade** desenha uma
barra por forma de consulta (ocorrências e tempo somado) sobre as
camadas. Fontes do sistema, sem CDN.

![Print da torre de perfuração, das camadas e da caixa de testemunho](assets/print.png)

## Como usar

```sh
bin/ara438 demo            # demonstração com o log fictício embutido
bin/ara438 scan app.log    # sonda um arquivo local de log/EXPLAIN
bin/ara438 serve           # torre em http://127.0.0.1:4380
bin/ara438 grafico         # regenera assets/grafico.svg
bin/ara438 help            # ajuda
```

Ou com o Makefile: `make demo`, `make test`, `make serve`,
`make grafico`, `make check` (testes + gráfico conferido byte a byte).

### API JSON local

| Rota | Método | Resposta |
| --- | --- | --- |
| `/` | GET | a torre de perfuração (HTML) |
| `/api/saude` | GET | `{"ok":true,...}` |
| `/api/exemplo` | GET | sondagem do log fictício embutido (+ o texto) |
| `/api/sondar` | POST | corpo `{"texto":"<log e/ou EXPLAIN>"}` → sondagem |

Status: 200 sucesso, 400 entrada inválida, 404 rota desconhecida, 405
método não permitido na rota. A API só recebe o texto que você mandar —
não lê arquivos do disco.

## O exemplo embutido

O `demo` sonda um log fictício de uma loja com os problemas plantados de
propósito, e a saída é determinística:

- **24 consultas · 10 formas · 1 forma em N+1 provável · 6 linhas de
  EXPLAIN**;
- o N+1: 12 consultas idênticas de `itens_pedido WHERE pedido_id = ?`
  (38,4 ms somados);
- `Seq Scan` em `pedidos` com **184.203 linhas** estimadas e nó `Sort`
  de 312 linhas, na consulta mais lenta (**842,5 ms**);
- varredura `ALL` em `relatorios` (98.231 linhas) com `Using filesort`
  e `Using temporary` (512,3 ms);
- tempo somado **2.248,5 ms**, **19 achados** (5 alta · 9 média ·
  5 info), profundidade máxima da amostra **965 m**;
- **8 índices sugeridos**, entre eles
  `CREATE INDEX idx_itens_pedido_pedido_id ON itens_pedido (pedido_id);`
  e `CREATE INDEX idx_pedidos_status_criado_em ON pedidos (status, criado_em);`.

![Gráfico de profundidade das formas do exemplo, gerado pelo código](assets/grafico.svg)

O gráfico acima é gerado pelo próprio código (`bin/ara438 grafico`) e
conferido byte a byte nos testes e no CI.

## Privacidade e limitações

- **100% local, sem rede**: nenhum dado sai da máquina; o servidor
  escuta apenas em `127.0.0.1:4380`. Logs costumam conter dados reais
  nos literais — a Sonda não os envia a lugar nenhum, mas trate o
  arquivo com o cuidado de sempre.
- **Nunca conecta em banco nem executa SQL**: só lê o texto que você
  entregar (arquivo no `scan`, colado na folha de campo).
- **Heurísticas, não verdades**: forma repetida *sugere* N+1 (pode ser
  um lote legítimo); `Seq Scan` em tabela pequena pode ser o plano
  certo; os limiares (5 repetições, 100/500 ms, 10 mil linhas) são
  regras de bolso.
- **Sugestões não são ordens**: todo índice sugerido precisa ser
  validado com `EXPLAIN` (idealmente `EXPLAIN ANALYZE`) antes e depois,
  em ambiente seguro — índice novo custa escrita e espaço, e pode já
  existir um equivalente que o texto do log não mostra.
- O parser é propositalmente simples (não é um parser SQL completo):
  CTEs complexas, subconsultas aninhadas e dialetos exóticos podem
  escapar ou gerar leitura parcial. A profundidade em metros é a
  metáfora da interface, não uma medição.

## Desenvolvimento

Rust só com a biblioteca padrão — **zero crates externas**, nada é
baixado para compilar. `cargo test` roda os testes de núcleo, exemplo,
API e gráfico; o CI (Ubuntu 24.04) compila em release, roda o `demo` e
confere `assets/grafico.svg` byte a byte.

## Licença

MIT — veja [LICENSE](LICENSE).
