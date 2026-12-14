//! Testes de integração do ARA 438 — Sonda: núcleo, API e gráfico.

use ara438::exemplo::{exemplo, texto_demo, LOG_EXEMPLO};
use ara438::grafico::grafico_svg;
use ara438::json::analisar;
use ara438::nucleo::sondar;
use ara438::web::tratar;

#[test]
fn demo_e_deterministica_e_tem_ancoras() {
    let demo = texto_demo();
    assert_eq!(demo, texto_demo());
    assert!(demo.contains("ARA 438 — Sonda · A consulta, sondada até o fundo"));
    assert!(demo.contains(
        "24 consulta(s) · 10 forma(s) distinta(s) · 1 forma(s) em N+1 provável · 6 linha(s) de EXPLAIN"
    ));
    assert!(demo.contains("mais lenta 842,5 ms · profundidade máxima da amostra 965 m"));
    assert!(demo.contains("achados: 5 alta · 9 média · 5 info · 8 índice(s) sugerido(s)"));
    assert!(demo.contains("N+1 provável: a mesma forma repetiu 12 vezes"));
    assert!(demo.contains("Seq Scan em pedidos (184.203 linhas estimadas)"));
    assert!(demo.contains("CREATE INDEX idx_itens_pedido_pedido_id ON itens_pedido (pedido_id);"));
    assert!(
        demo.contains("CREATE INDEX idx_pedidos_status_criado_em ON pedidos (status, criado_em);")
    );
}

#[test]
fn sondagem_do_exemplo() {
    let s = sondar(LOG_EXEMPLO);
    assert_eq!(s, exemplo());
    assert_eq!(s.achados.len(), 19);
    assert_eq!(s.contar("alta"), 5);
    assert_eq!(s.contar("media"), 9);
    assert_eq!(s.contar("info"), 5);
    assert_eq!(s.indices.len(), 8);
    assert_eq!(s.contar_tipo("n-mais-um"), 1);
    assert_eq!(s.contar_tipo("seq-scan"), 1);
    assert_eq!(s.contar_tipo("full-scan"), 1);
    assert_eq!(s.contar_tipo("filesort"), 1);
    assert_eq!(s.contar_tipo("ordenacao-cara"), 1);
    assert_eq!(s.contar_tipo("consulta-lenta"), 5);
    assert_eq!(s.profundidade_maxima_m(), 965);
    // Nenhum índice redundante de prefixo nem só de chave primária.
    assert!(!s
        .indices
        .iter()
        .any(|i| i.ddl.contains("pedidos (status);")));
    assert!(!s
        .indices
        .iter()
        .any(|i| i.colunas == vec!["id".to_string()]));
}

#[test]
fn api_json_completa() {
    let resposta = tratar("GET", "/api/exemplo", "");
    assert_eq!(resposta.status, 200);
    let documento = analisar(&resposta.corpo).unwrap();
    let resumo = documento.campo("resumo").unwrap();
    assert_eq!(
        resumo.campo("consultas"),
        Some(&ara438::json::Valor::inteiro(24))
    );
    assert_eq!(
        resumo.campo("linhas_examinadas_max"),
        Some(&ara438::json::Valor::inteiro(184203))
    );
    assert_eq!(
        resumo.campo("profundidade_maxima_m"),
        Some(&ara438::json::Valor::inteiro(965))
    );

    let mut texto = String::new();
    for id in 1..=5 {
        texto.push_str(&format!(
            "SELECT nome FROM autores WHERE livro_id = {};\n",
            id
        ));
    }
    let corpo = format!(
        "{{\"texto\":{}}}",
        ara438::json::Valor::texto(texto).para_texto()
    );
    let post = tratar("POST", "/api/sondar", &corpo);
    assert_eq!(post.status, 200);
    let documento = analisar(&post.corpo).unwrap();
    assert_eq!(
        documento
            .campo("resumo")
            .and_then(|r| r.campo("formas_n_mais_um")),
        Some(&ara438::json::Valor::inteiro(1))
    );
}

#[test]
fn api_status_de_erro() {
    assert_eq!(tratar("GET", "/", "").status, 200);
    assert!(tratar("GET", "/", "").corpo.contains("Caixa de testemunho"));
    assert!(tratar("GET", "/", "").corpo.contains("camada c-folhelho"));
    assert_eq!(tratar("GET", "/api/saude", "").status, 200);
    assert_eq!(tratar("POST", "/api/sondar", "isto não é json").status, 400);
    assert_eq!(tratar("POST", "/api/sondar", "{}").status, 400);
    assert_eq!(tratar("POST", "/api/sondar", "{\"texto\":42}").status, 400);
    assert_eq!(tratar("GET", "/rota-que-nao-existe", "").status, 404);
    assert_eq!(tratar("DELETE", "/api/exemplo", "").status, 405);
    assert_eq!(tratar("GET", "/api/sondar", "").status, 405);
    assert_eq!(tratar("POST", "/", "{}").status, 405);
}

#[test]
fn grafico_byte_a_byte() {
    let esperado =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/grafico.svg"))
            .unwrap();
    assert_eq!(grafico_svg(&exemplo()), esperado);
    assert!(esperado.contains("perfil de profundidade das formas"));
    assert!(esperado.contains("folhelho · 780 m"));
}

#[test]
fn scan_de_texto_qualquer() {
    // Só EXPLAIN, sem consulta: ainda sonda.
    let s = sondar("Seq Scan on eventos  (cost=0.00..900.00 rows=50000 width=32)\n");
    assert_eq!(s.consultas.len(), 0);
    assert_eq!(s.seq_scans, 1);
    assert_eq!(s.contar_tipo("seq-scan"), 1);
    // Texto sem nada reconhecível não quebra.
    let vazio = sondar("bom dia, canteiro\n");
    assert_eq!(vazio.contar_tipo("sem-consultas"), 1);
}
