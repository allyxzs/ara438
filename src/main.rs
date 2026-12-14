//! Linha de comando do ARA 438 — Sonda.
//!
//! Comandos: `demo`, `scan <arquivo>`, `serve`, `grafico [arquivo]` e
//! `help`. Sem argumentos, mostra a demonstração. O `scan` lê um arquivo
//! local de log/EXPLAIN — nunca conecta em banco de dados.

use ara438::exemplo::{exemplo, texto_demo};
use ara438::grafico::grafico_svg;
use ara438::nucleo::{inteiro_pt, relatorio, sondar};
use std::process::ExitCode;

const AJUDA: &str = "\
ARA 438 — Sonda · A consulta, sondada até o fundo

Sonda local de consultas SQL em Rust só com a biblioteca padrão: nenhuma
crate externa, nenhuma rede. Lê texto de logs e de saídas de EXPLAIN já
existentes e aponta N+1 provável (mesma forma repetida), varreduras
completas (Seq Scan / tipo ALL), ordenações caras (filesort, Sort,
tabela temporária) e índices sugeridos a partir de WHERE/JOIN/ORDER BY.
Nunca conecta em banco de dados nem executa SQL. A interface web escuta
apenas em 127.0.0.1:4380.

Uso: bin/ara438 <comando> [argumentos]

Comandos:
  demo                  demonstração com o log fictício embutido
                        (saída determinística)
  scan <arquivo>        sonda um arquivo local de log e/ou EXPLAIN
  serve                 torre de perfuração em http://127.0.0.1:4380
  grafico [arquivo]     gera o gráfico SVG de profundidade das formas
                        (padrão: assets/grafico.svg)
  help                  esta ajuda

Formatos lidos: linhas com SELECT/INSERT/UPDATE/DELETE (prefixos de log
e \"duration: … ms\" são entendidos, inclusive o slow log do MySQL com
\"# Query_time:\"), consultas em várias linhas e linhas de EXPLAIN do
PostgreSQL (Seq Scan, Index Scan, Sort, Filter:) e do MySQL (tabela com
tipo ALL, Using filesort, Using temporary).
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let comando = args.first().map(|s| s.as_str()).unwrap_or("demo");
    let resultado = executar(comando, &args[1.min(args.len())..]);
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(mensagem) => {
            eprintln!("erro: {}", mensagem);
            ExitCode::FAILURE
        }
    }
}

fn executar(comando: &str, args: &[String]) -> Result<(), String> {
    match comando {
        "demo" => {
            print!("{}", texto_demo());
            Ok(())
        }
        "help" | "--help" | "-h" | "ajuda" => {
            print!("{}", AJUDA);
            Ok(())
        }
        "scan" => {
            let arquivo = args
                .first()
                .ok_or_else(|| "uso: bin/ara438 scan <arquivo>".to_string())?;
            let texto = std::fs::read_to_string(arquivo)
                .map_err(|e| format!("não consegui ler {}: {}", arquivo, e))?;
            let sondagem = sondar(&texto);
            print!(
                "{}",
                relatorio(&sondagem, &format!("Sondagem de {}.", arquivo))
            );
            Ok(())
        }
        "serve" => ara438::web::servir(),
        "grafico" => {
            let destino = args
                .first()
                .map(|s| s.as_str())
                .unwrap_or("assets/grafico.svg");
            let svg = grafico_svg(&exemplo());
            std::fs::write(destino, &svg)
                .map_err(|e| format!("não consegui gravar {}: {}", destino, e))?;
            println!(
                "Gráfico gravado em {} ({} bytes).",
                destino,
                inteiro_pt(svg.len() as u64)
            );
            Ok(())
        }
        outro => Err(format!("comando desconhecido: {}\n\n{}", outro, AJUDA)),
    }
}
