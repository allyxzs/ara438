//! `assets/grafico.svg` gerado pelo código: perfil de profundidade do
//! exemplo embutido — camadas geológicas ao fundo e, sobre elas, uma
//! barra horizontal por forma de consulta (comprimento = ocorrências,
//! com o tempo somado ao lado). Saída determinística, conferida byte a
//! byte nos testes e no CI.

use crate::nucleo::{inteiro_pt, ms_pt, Sondagem};

fn escapar(texto: &str) -> String {
    texto
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn truncar(texto: &str, maximo: usize) -> String {
    if texto.chars().count() <= maximo {
        texto.to_string()
    } else {
        let corte: String = texto.chars().take(maximo - 1).collect();
        format!("{}…", corte)
    }
}

/// Camadas do perfil: (nome, profundidade inicial em m, cor).
const CAMADAS: &[(&str, u32, &str)] = &[
    ("solo", 0, "#8a6a44"),
    ("areia", 180, "#c9a86a"),
    ("argila", 380, "#a9744f"),
    ("arenito", 580, "#b98d5e"),
    ("folhelho", 780, "#6e6257"),
    ("calcário", 980, "#9a958a"),
];

pub fn grafico_svg(sondagem: &Sondagem) -> String {
    // Tela 880×460. Área das barras: x 330..800; profundidade 0..1200 m
    // mapeada em y 96..404. Cada forma vira uma barra na "profundidade"
    // das suas ocorrências: mais repetida, mais funda e mais longa.
    let maximo = sondagem
        .formas
        .iter()
        .map(|f| f.ocorrencias)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut s = String::new();
    s.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"880\" height=\"460\" viewBox=\"0 0 880 460\">\n");
    s.push_str("<rect width=\"880\" height=\"460\" fill=\"#e9e2d2\"/>\n");
    s.push_str(&format!(
        "<text x=\"36\" y=\"40\" font-family=\"Georgia, serif\" font-size=\"24\" fill=\"#33291d\">{}</text>\n",
        escapar("ARA 438 — Sonda · perfil de profundidade das formas")
    ));
    s.push_str(&format!(
        "<text x=\"36\" y=\"64\" font-family=\"Georgia, serif\" font-size=\"14\" fill=\"#6b5d49\">{}</text>\n",
        escapar(&format!(
            "exemplo embutido · {} consultas · {} formas · {} em N+1 provável · tempo somado {}",
            sondagem.consultas.len(),
            sondagem.formas.len(),
            sondagem.formas_n_mais_um(),
            ms_pt(sondagem.duracao_total_ms())
        ))
    ));

    // Camadas geológicas horizontais com profundidades.
    let y_de = |metros: f64| 96.0 + (metros / 1200.0) * 308.0;
    for (i, (nome, inicio, cor)) in CAMADAS.iter().enumerate() {
        let fim = CAMADAS.get(i + 1).map(|c| c.1).unwrap_or(1200);
        let y = y_de(*inicio as f64);
        let altura = y_de(fim as f64) - y;
        s.push_str(&format!(
            "<rect x=\"330\" y=\"{:.1}\" width=\"470\" height=\"{:.1}\" fill=\"{}\"/>\n",
            y, altura, cor
        ));
        s.push_str(&format!(
            "<text x=\"322\" y=\"{:.1}\" text-anchor=\"end\" font-family=\"Georgia, serif\" font-size=\"12\" fill=\"#5d4f3a\">{} · {} m</text>\n",
            y + 15.0,
            escapar(nome),
            inteiro_pt(*inicio as u64)
        ));
        // Hachuras discretas da camada.
        let mut hx = 342.0;
        while hx < 790.0 {
            s.push_str(&format!(
                "<line x1=\"{:.0}\" y1=\"{:.1}\" x2=\"{:.0}\" y2=\"{:.1}\" stroke=\"rgba(51,41,29,0.18)\" stroke-width=\"2\"/>\n",
                hx,
                y + altura - 7.0,
                hx + 12.0,
                y + altura - 13.0
            ));
            hx += 46.0;
        }
    }

    // Barras por forma, da mais repetida (mais funda) à mais rasa.
    let total = sondagem.formas.len().max(1);
    for (i, forma) in sondagem.formas.iter().enumerate() {
        // Posição vertical espalhada pelo perfil, repetidas mais fundo.
        let fracao = if total == 1 {
            0.75
        } else {
            1.0 - (i as f64 / (total - 1) as f64) * 0.82
        };
        let y = 96.0 + fracao * 286.0;
        let largura = (forma.ocorrencias as f64 / maximo as f64) * 400.0;
        let cor = if forma.ocorrencias >= 10 {
            "#a33327"
        } else if forma.ocorrencias >= 5 {
            "#c46a1e"
        } else if forma.ocorrencias >= 3 {
            "#8a6d1f"
        } else {
            "#3f5d50"
        };
        s.push_str(&format!(
            "<rect x=\"336\" y=\"{:.1}\" width=\"{:.1}\" height=\"15\" fill=\"{}\" stroke=\"#33291d\" stroke-width=\"1\"/>\n",
            y, largura.max(10.0), cor
        ));
        s.push_str(&format!(
            "<text x=\"{:.1}\" y=\"{:.1}\" font-family=\"monospace\" font-size=\"12\" fill=\"#33291d\">{}× · {}</text>\n",
            336.0 + largura.max(10.0) + 8.0,
            y + 12.0,
            forma.ocorrencias,
            escapar(&ms_pt(forma.duracao_total_ms))
        ));
        s.push_str(&format!(
            "<text x=\"36\" y=\"{:.1}\" font-family=\"monospace\" font-size=\"11\" fill=\"#4c3f2e\">{}</text>\n",
            y + 12.0,
            escapar(&truncar(&forma.forma, 44))
        ));
    }

    // Haste da sonda descendo pelo perfil.
    s.push_str("<line x1=\"565\" y1=\"78\" x2=\"565\" y2=\"392\" stroke=\"#2c2c30\" stroke-width=\"4\"/>\n");
    s.push_str("<polygon points=\"553,392 577,392 565,414\" fill=\"#2c2c30\"/>\n");
    s.push_str("<text x=\"36\" y=\"438\" font-family=\"Georgia, serif\" font-size=\"13\" fill=\"#6b5d49\">vermelho: N+1 provável (≥10×) · laranja: repetição forte (≥5×) · barra = ocorrências da forma no log</text>\n");
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::exemplo::exemplo;

    #[test]
    fn grafico_confere_com_o_arquivo() {
        let esperado =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/grafico.svg"))
                .expect("assets/grafico.svg deve existir");
        assert_eq!(grafico_svg(&exemplo()), esperado);
        assert!(esperado.contains("perfil de profundidade"));
        assert!(esperado.contains("12×"));
    }
}
