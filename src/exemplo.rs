//! Exemplo embutido determinístico: log e EXPLAIN fictícios de uma loja,
//! com os problemas clássicos plantados de propósito. Nenhum banco real,
//! nenhum dado real — só texto para a broca descer sempre igual.

use crate::nucleo::{relatorio, sondar, Sondagem};

/// Log fictício. Problemas plantados:
/// - listagem de pedidos pendentes com `SELECT *`, `Seq Scan` em
///   184.203 linhas, nó `Sort` e `ORDER BY` sem `LIMIT` (842,5 ms);
/// - N+1 clássico: 12 consultas idênticas de itens por `pedido_id`;
/// - JOIN pedidos×clientes filtrando `status`/`criado_em` (128,4 ms);
/// - `LIKE '%teclado%'` em produtos e `lower(email)` repetido 4 vezes;
/// - paginação com `OFFSET 100000` em eventos;
/// - relatório com varredura `ALL`, `Using filesort` e
///   `Using temporary` no EXPLAIN do MySQL (512,3 ms);
/// - um `Index Scan` saudável em clientes, para contrastar.
pub const LOG_EXEMPLO: &str = "\
# Log fictício da loja-exemplo — só texto, nenhum banco foi consultado
2026-01-05 09:14:02 duration: 842.5 ms statement: SELECT * FROM pedidos WHERE status = 'pendente' ORDER BY criado_em DESC;
Seq Scan on pedidos  (cost=0.00..18420.33 rows=184203 width=96) (actual time=12.400..801.200 rows=312 loops=1)
  Filter: ((status)::text = 'pendente'::text)
Sort  (cost=18452.10..18452.88 rows=312 width=96) (actual time=805.100..812.700 rows=312 loops=1)
  Sort Key: criado_em DESC
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 101;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 102;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 103;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 104;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 105;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 106;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 107;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 108;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 109;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 110;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 111;
2026-01-05 09:14:03 duration: 3.2 ms statement: SELECT id, produto_id, quantidade FROM itens_pedido WHERE pedido_id = 112;
2026-01-05 09:15:10 duration: 128.4 ms statement: SELECT p.id, c.nome FROM pedidos p JOIN clientes c ON c.id = p.cliente_id WHERE p.status = 'pago' AND p.criado_em >= '2026-01-01' ORDER BY p.criado_em DESC LIMIT 50;
2026-01-05 09:16:44 duration: 214.7 ms statement: SELECT id, nome, preco FROM produtos WHERE nome LIKE '%teclado%';
2026-01-05 09:17:01 duration: 386.9 ms statement: SELECT id, tipo, criado_em FROM eventos ORDER BY criado_em DESC LIMIT 20 OFFSET 100000;
2026-01-05 09:18:20 duration: 512.3 ms statement: SELECT regiao, sum(total) FROM relatorios WHERE ano = 2025 GROUP BY regiao ORDER BY sum(total) DESC;
| 1 | SIMPLE | relatorios | ALL | NULL | NULL | NULL | NULL | 98231 | Using filesort; Using temporary |
2026-01-05 09:19:00 duration: 18.6 ms statement: SELECT id, nome FROM clientes WHERE lower(email) = 'ana@exemplo.com';
2026-01-05 09:19:00 duration: 18.6 ms statement: SELECT id, nome FROM clientes WHERE lower(email) = 'bia@exemplo.com';
2026-01-05 09:19:00 duration: 18.6 ms statement: SELECT id, nome FROM clientes WHERE lower(email) = 'caio@exemplo.com';
2026-01-05 09:19:00 duration: 18.6 ms statement: SELECT id, nome FROM clientes WHERE lower(email) = 'duda@exemplo.com';
2026-01-05 09:20:12 duration: 6.1 ms statement: UPDATE estoque SET quantidade = quantidade - 1 WHERE produto_id = 77;
2026-01-05 09:21:00 duration: 44.0 ms statement: DELETE FROM sessoes WHERE expira_em < '2026-01-05 00:00:00';
2026-01-05 09:21:30 duration: 0.8 ms statement: SELECT id, nome FROM clientes WHERE id = 42;
Index Scan using clientes_pkey on clientes  (cost=0.29..8.31 rows=1 width=40) (actual time=0.020..0.021 rows=1 loops=1)
";

pub fn exemplo() -> Sondagem {
    sondar(LOG_EXEMPLO)
}

pub fn texto_demo() -> String {
    let sondagem = exemplo();
    let mut s = relatorio(
        &sondagem,
        "Demonstração com o log fictício embutido (problemas plantados de propósito).",
    );
    s.push_str(
        "\nPara sondar um arquivo seu: bin/ara438 scan <arquivo-de-log-ou-explain>\n\
         Para a torre de perfuração: bin/ara438 serve  →  http://127.0.0.1:4380\n",
    );
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn valores_ancora_do_exemplo() {
        let s = exemplo();
        // 1 listagem + 12 itens (N+1) + join + like + offset + relatório
        // + 4 lower(email) + update + delete + busca por id = 24.
        assert_eq!(s.consultas.len(), 24);
        assert_eq!(s.formas.len(), 10);
        assert_eq!(s.formas[0].ocorrencias, 12);
        assert_eq!(s.formas_n_mais_um(), 1);
        // Seq Scan + Filter + Sort + Sort Key + linha MySQL + Index Scan.
        assert_eq!(s.linhas_explain, 6);
        assert_eq!(s.seq_scans, 1);
        assert_eq!(s.full_scans, 1);
        assert_eq!(s.index_scans, 1);
        assert_eq!(s.filesorts, 1);
        assert_eq!(s.sorts, 1);
        assert_eq!(s.temporarios, 1);
        assert_eq!(s.linhas_examinadas_max, 184203);
        // 842,5 + 12×3,2 + 128,4 + 214,7 + 386,9 + 512,3 + 4×18,6
        // + 6,1 + 44,0 + 0,8 = 2.248,5 ms.
        assert!((s.duracao_total_ms() - 2248.5).abs() < 0.001);
        assert!((s.duracao_max_ms() - 842.5).abs() < 0.001);
        assert_eq!(s.com_duracao(), 24);
    }
}
