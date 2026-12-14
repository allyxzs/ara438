//! Interface web local e API JSON, servidor HTTP mínimo em `std::net`.
//!
//! Escuta somente em `127.0.0.1:4380`. A decisão de rotas fica em
//! [`tratar`], função pura (método, caminho, corpo) → resposta, testável
//! sem abrir socket.
//!
//! Rotas:
//! - `GET /` — a torre de perfuração sobre as camadas geológicas;
//! - `GET /api/saude` — `{"ok":true,...}`;
//! - `GET /api/exemplo` — sondagem do log fictício embutido (+ o texto);
//! - `POST /api/sondar` — corpo `{"texto":"<log e/ou EXPLAIN>"}`.
//!
//! Status: 200 sucesso, 400 entrada inválida, 404 rota desconhecida,
//! 405 método não permitido na rota. A API nunca lê arquivos do disco,
//! nunca conecta em banco e nunca executa SQL: recebe texto e devolve
//! a sondagem.

use crate::exemplo::{exemplo, LOG_EXEMPLO};
use crate::json::{analisar, Valor};
use crate::nucleo::{sondar, Sondagem};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

#[derive(Debug, Clone, PartialEq)]
pub struct Resposta {
    pub status: u16,
    pub tipo: &'static str,
    pub corpo: String,
}

fn json_resposta(status: u16, valor: Valor) -> Resposta {
    Resposta {
        status,
        tipo: "application/json; charset=utf-8",
        corpo: valor.para_texto(),
    }
}

fn erro(status: u16, mensagem: &str) -> Resposta {
    json_resposta(
        status,
        Valor::objeto(vec![
            ("ok", Valor::Bool(false)),
            ("erro", Valor::texto(mensagem)),
        ]),
    )
}

fn arredondar1(ms: f64) -> Valor {
    Valor::Numero((ms * 10.0).round() / 10.0)
}

/// Sondagem → JSON da API.
pub fn sondagem_para_json(sondagem: &Sondagem) -> Valor {
    let formas: Vec<Valor> = sondagem
        .formas
        .iter()
        .map(|f| {
            Valor::objeto(vec![
                ("forma", Valor::texto(&f.forma)),
                ("ocorrencias", Valor::inteiro(f.ocorrencias as i64)),
                ("primeira_linha", Valor::inteiro(f.primeira_linha as i64)),
                (
                    "linhas",
                    Valor::Lista(f.linhas.iter().map(|l| Valor::inteiro(*l as i64)).collect()),
                ),
                ("duracao_total_ms", arredondar1(f.duracao_total_ms)),
                ("duracao_max_ms", arredondar1(f.duracao_max_ms)),
                ("exemplo", Valor::texto(&f.exemplo)),
                (
                    "tabelas",
                    Valor::Lista(f.tabelas.iter().map(Valor::texto).collect()),
                ),
            ])
        })
        .collect();
    let achados: Vec<Valor> = sondagem
        .achados
        .iter()
        .map(|a| {
            Valor::objeto(vec![
                ("severidade", Valor::texto(a.severidade)),
                ("tipo", Valor::texto(a.tipo)),
                (
                    "linha",
                    match a.linha {
                        Some(l) => Valor::inteiro(l as i64),
                        None => Valor::Nulo,
                    },
                ),
                ("mensagem", Valor::texto(&a.mensagem)),
                ("profundidade_m", Valor::inteiro(a.profundidade_m as i64)),
            ])
        })
        .collect();
    let indices: Vec<Valor> = sondagem
        .indices
        .iter()
        .map(|i| {
            Valor::objeto(vec![
                ("tabela", Valor::texto(&i.tabela)),
                (
                    "colunas",
                    Valor::Lista(i.colunas.iter().map(Valor::texto).collect()),
                ),
                ("ddl", Valor::texto(&i.ddl)),
                ("motivo", Valor::texto(&i.motivo)),
                ("suporte", Valor::inteiro(i.suporte as i64)),
            ])
        })
        .collect();
    Valor::objeto(vec![
        ("ok", Valor::Bool(true)),
        ("nome", Valor::texto(crate::NOME)),
        ("slogan", Valor::texto(crate::SLOGAN)),
        (
            "resumo",
            Valor::objeto(vec![
                ("consultas", Valor::inteiro(sondagem.consultas.len() as i64)),
                ("formas", Valor::inteiro(sondagem.formas.len() as i64)),
                (
                    "formas_n_mais_um",
                    Valor::inteiro(sondagem.formas_n_mais_um() as i64),
                ),
                (
                    "linhas_explain",
                    Valor::inteiro(sondagem.linhas_explain as i64),
                ),
                ("seq_scans", Valor::inteiro(sondagem.seq_scans as i64)),
                ("full_scans", Valor::inteiro(sondagem.full_scans as i64)),
                ("index_scans", Valor::inteiro(sondagem.index_scans as i64)),
                ("filesorts", Valor::inteiro(sondagem.filesorts as i64)),
                ("sorts", Valor::inteiro(sondagem.sorts as i64)),
                ("temporarios", Valor::inteiro(sondagem.temporarios as i64)),
                (
                    "linhas_examinadas_max",
                    Valor::inteiro(sondagem.linhas_examinadas_max as i64),
                ),
                ("duracao_total_ms", arredondar1(sondagem.duracao_total_ms())),
                ("duracao_max_ms", arredondar1(sondagem.duracao_max_ms())),
                ("com_duracao", Valor::inteiro(sondagem.com_duracao() as i64)),
                ("alta", Valor::inteiro(sondagem.contar("alta") as i64)),
                ("media", Valor::inteiro(sondagem.contar("media") as i64)),
                ("info", Valor::inteiro(sondagem.contar("info") as i64)),
                ("indices", Valor::inteiro(sondagem.indices.len() as i64)),
                (
                    "profundidade_maxima_m",
                    Valor::inteiro(sondagem.profundidade_maxima_m() as i64),
                ),
            ]),
        ),
        ("formas", Valor::Lista(formas)),
        ("achados", Valor::Lista(achados)),
        ("indices", Valor::Lista(indices)),
    ])
}

/// Decisão de rotas, pura e testável.
pub fn tratar(metodo: &str, caminho: &str, corpo: &str) -> Resposta {
    let rota = caminho.split('?').next().unwrap_or(caminho);
    match (metodo, rota) {
        ("GET", "/") => Resposta {
            status: 200,
            tipo: "text/html; charset=utf-8",
            corpo: pagina(),
        },
        ("GET", "/api/saude") => json_resposta(
            200,
            Valor::objeto(vec![
                ("ok", Valor::Bool(true)),
                ("nome", Valor::texto(crate::NOME)),
                ("slogan", Valor::texto(crate::SLOGAN)),
                ("porta", Valor::inteiro(crate::PORTA as i64)),
                ("endereco", Valor::texto(crate::ENDERECO)),
            ]),
        ),
        ("GET", "/api/exemplo") => {
            let mut documento = sondagem_para_json(&exemplo());
            if let Valor::Objeto(campos) = &mut documento {
                campos.push(("texto_exemplo".to_string(), Valor::texto(LOG_EXEMPLO)));
            }
            json_resposta(200, documento)
        }
        ("POST", "/api/sondar") => {
            let documento = match analisar(corpo) {
                Ok(v) => v,
                Err(e) => return erro(400, &format!("JSON inválido: {}", e)),
            };
            let texto = match documento.campo("texto").and_then(|v| v.como_texto()) {
                Some(t) => t.to_string(),
                None => return erro(400, "corpo esperado: {\"texto\": \"<log e/ou EXPLAIN>\"}"),
            };
            if texto.len() > 1_000_000 {
                return erro(400, "texto grande demais (limite de 1 MB)");
            }
            json_resposta(200, sondagem_para_json(&sondar(&texto)))
        }
        (_, "/") | (_, "/api/saude") | (_, "/api/exemplo") | (_, "/api/sondar") => {
            erro(405, "método não permitido nesta rota")
        }
        _ => erro(404, "rota desconhecida"),
    }
}

/// Sobe o servidor em 127.0.0.1:4380 (bloqueante).
pub fn servir() -> Result<(), String> {
    let ouvinte = TcpListener::bind((crate::ENDERECO, crate::PORTA)).map_err(|e| {
        format!(
            "não consegui escutar em {}:{}: {}",
            crate::ENDERECO,
            crate::PORTA,
            e
        )
    })?;
    println!(
        "{} · {} — torre em http://{}:{} (Ctrl+C para parar)",
        crate::NOME,
        crate::SLOGAN,
        crate::ENDERECO,
        crate::PORTA
    );
    for fluxo in ouvinte.incoming() {
        match fluxo {
            Ok(fluxo) => {
                std::thread::spawn(move || {
                    let _ = atender(fluxo);
                });
            }
            Err(_) => continue,
        }
    }
    Ok(())
}

fn atender(mut fluxo: TcpStream) -> std::io::Result<()> {
    let _ = fluxo.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let mut dados: Vec<u8> = Vec::new();
    let mut pedaco = [0u8; 8192];
    let mut cabecalho_fim: Option<usize> = None;
    let mut tamanho_corpo = 0usize;
    loop {
        let lidos = fluxo.read(&mut pedaco)?;
        if lidos == 0 {
            break;
        }
        dados.extend_from_slice(&pedaco[..lidos]);
        if cabecalho_fim.is_none() {
            if let Some(pos) = encontrar(&dados, b"\r\n\r\n") {
                cabecalho_fim = Some(pos + 4);
                let cabecalho = String::from_utf8_lossy(&dados[..pos]).to_lowercase();
                for linha in cabecalho.lines() {
                    if let Some(valor) = linha.strip_prefix("content-length:") {
                        tamanho_corpo = valor.trim().parse().unwrap_or(0);
                    }
                }
                if tamanho_corpo > 2_000_000 {
                    let resposta = erro(400, "corpo grande demais");
                    return escrever(&mut fluxo, &resposta);
                }
            } else if dados.len() > 64_000 {
                let resposta = erro(400, "cabeçalho grande demais");
                return escrever(&mut fluxo, &resposta);
            }
        }
        if let Some(fim) = cabecalho_fim {
            if dados.len() >= fim + tamanho_corpo {
                break;
            }
        }
    }
    let texto = String::from_utf8_lossy(&dados).to_string();
    let primeira = texto.lines().next().unwrap_or("").to_string();
    let mut partes = primeira.split_whitespace();
    let metodo = partes.next().unwrap_or("GET").to_string();
    let caminho = partes.next().unwrap_or("/").to_string();
    let corpo = match encontrar(&dados, b"\r\n\r\n") {
        Some(pos) => String::from_utf8_lossy(&dados[pos + 4..]).to_string(),
        None => String::new(),
    };
    let resposta = tratar(&metodo, &caminho, &corpo);
    escrever(&mut fluxo, &resposta)
}

fn encontrar(dados: &[u8], agulha: &[u8]) -> Option<usize> {
    dados
        .windows(agulha.len())
        .position(|janela| janela == agulha)
}

fn escrever(fluxo: &mut TcpStream, resposta: &Resposta) -> std::io::Result<()> {
    let razao = match resposta.status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "OK",
    };
    let cabecalho = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        resposta.status,
        razao,
        resposta.tipo,
        resposta.corpo.len()
    );
    fluxo.write_all(cabecalho.as_bytes())?;
    fluxo.write_all(resposta.corpo.as_bytes())?;
    fluxo.flush()
}

/// A página: um canteiro de sondagem. À esquerda, a folha de campo onde
/// se cola o log; no centro, a torre de perfuração (derrick em SVG) com
/// a haste/broca descendo pelas camadas geológicas etiquetadas por
/// profundidade; à direita, a caixa de testemunho de madeira com as
/// amostras (achados) etiquetadas e as fichas de índices sugeridos.
/// Abaixo da torre, o gráfico de profundidade das formas. Fontes do
/// sistema, sem CDN, sem rede além do próprio loopback.
pub fn pagina() -> String {
    let exemplo_escapado = LOG_EXEMPLO
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    PAGINA.replace("<!--LOG_EXEMPLO-->", &exemplo_escapado)
}

const PAGINA: &str = r##"<!DOCTYPE html>
<html lang="pt-BR">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>ARA 438 — Sonda · A consulta, sondada até o fundo</title>
<style>
  * { box-sizing: border-box; }
  body { margin:0; font-family: Georgia, "Times New Roman", serif; color:#33291d;
    background: linear-gradient(#c7d3d8 0 190px, #a8b8a4 190px 232px, #7d8a6a 232px 262px, #5d4f3a 262px 100%);
    min-height:100vh; }
  .canteiro { display:flex; gap:18px; align-items:flex-start; justify-content:center;
    padding:24px 14px 36px; flex-wrap:wrap; }
  /* ---- folha de campo (entrada) ---- */
  .folha { width:370px; max-width:94vw; background:#f4ecd9; border:2px solid #8a6a44;
    box-shadow:6px 8px 0 rgba(51,41,29,.28); padding:16px 16px 14px 30px; position:relative; }
  .folha::before { content:""; position:absolute; left:12px; top:0; bottom:0; width:2px;
    background:repeating-linear-gradient(#b08d57 0 9px, transparent 9px 20px); }
  .folha h1 { font-size:27px; margin:0 0 2px; letter-spacing:.01em; }
  .folha .slogan { font-style:italic; color:#6b5d49; margin:0 0 12px; }
  .folha label { font-size:12.5px; letter-spacing:.06em; text-transform:uppercase; color:#7a5a33; }
  .folha textarea { width:100%; height:330px; margin:6px 0 10px; padding:9px; resize:vertical;
    font-family:ui-monospace,Menlo,Consolas,monospace; font-size:11.5px; line-height:1.45;
    background:repeating-linear-gradient(#fffdf4 0 20px,#e3d5b8 20px 21px);
    border:1px solid #c9b98f; color:#33291d; }
  .botao-perfurar { width:100%; padding:12px; border:2px solid #4c3a22; cursor:pointer;
    background:#a33327; color:#f7efdb; font-family:inherit; font-size:17px;
    box-shadow:0 4px 0 #6e2018; }
  .botao-perfurar:active { transform:translateY(3px); box-shadow:0 1px 0 #6e2018; }
  .folha .nota { font-size:12.5px; color:#6b5d49; line-height:1.55; margin:11px 0 0; }
  /* ---- torre + subsolo ---- */
  .torre { width:430px; max-width:94vw; }
  .derrick { display:block; margin:0 auto; width:300px; max-width:80%; height:auto; }
  .placa { background:#2e2a23; color:#e8dcc0; border:3px solid #171410; text-align:center;
    font-family:ui-monospace,Menlo,Consolas,monospace; font-size:13px; line-height:1.6;
    padding:8px 10px; margin:2px 0 0; }
  .placa b { color:#e8b64c; font-weight:normal; }
  .subsolo { position:relative; height:540px; border:3px solid #3a2f20; border-top:6px solid #4c3f2e;
    overflow:hidden; margin-top:10px; }
  .camada { position:absolute; left:0; right:0; padding:5px 10px;
    font-size:12.5px; letter-spacing:.05em; text-transform:uppercase; }
  .camada .prof { float:right; font-family:ui-monospace,Menlo,Consolas,monospace;
    text-transform:none; letter-spacing:0; }
  .c-solo { top:0; height:8%; background:#8a6a44; color:#f4ecd9; }
  .c-areia { top:8%; height:16.7%; background:repeating-linear-gradient(0deg,#c9a86a 0 7px,#bd9c5c 7px 9px); color:#5d4a26; }
  .c-argila { top:24.7%; height:16.7%; background:repeating-linear-gradient(0deg,#a9744f 0 11px,#9c6847 11px 13px); color:#f4e3d2; }
  .c-arenito { top:41.4%; height:16.7%; background:repeating-linear-gradient(45deg,#b98d5e 0 9px,#ac7f52 9px 12px); color:#4c3a22; }
  .c-folhelho { top:58.1%; height:16.7%; background:repeating-linear-gradient(0deg,#6e6257 0 5px,#60554b 5px 7px); color:#e6ded2; }
  .c-calcario { top:74.8%; height:25.2%; background:repeating-linear-gradient(90deg,#9a958a 0 26px,#8d8880 26px 28px); color:#3a372f; }
  .haste { position:absolute; left:50%; top:0; width:9px; margin-left:-4.5px; height:6%;
    background:repeating-linear-gradient(0deg,#2c2c30 0 16px,#4a4a52 16px 19px);
    transition:height 1.4s ease-in-out; z-index:3; }
  .broca { position:absolute; left:50%; margin-left:-17px; width:0; height:0;
    border-left:17px solid transparent; border-right:17px solid transparent;
    border-top:30px solid #2c2c30; transition:top 1.4s ease-in-out; z-index:3; top:6%; }
  .furo { position:absolute; left:50%; top:0; width:26px; margin-left:-13px; height:100%;
    background:rgba(30,24,17,.35); z-index:2; }
  .leitura { position:absolute; right:10px; bottom:10px; z-index:4; background:#f4ecd9;
    border:2px solid #8a6a44; padding:6px 10px; transform:rotate(-1.5deg);
    font-family:ui-monospace,Menlo,Consolas,monospace; font-size:13px; }
  .perfil { background:#f4ecd9; border:3px solid #3a2f20; margin-top:12px; padding:10px 12px; }
  .perfil h2 { font-size:16px; margin:0 0 8px; }
  .perfil svg { width:100%; height:auto; display:block; }
  /* ---- caixa de testemunho ---- */
  .caixa { width:460px; max-width:94vw; background:#7a5a36; border:4px solid #543d22;
    box-shadow:6px 8px 0 rgba(51,41,29,.3); padding:14px; }
  .caixa > h2 { color:#f4ecd9; font-size:19px; margin:0 0 3px; }
  .caixa .sub { color:#e0cda6; font-style:italic; font-size:13.5px; margin:0 0 12px; }
  .grade { display:grid; grid-template-columns:1fr 1fr; gap:10px; }
  .amostra { background:#5d4426; padding:8px 8px 7px; border:1px solid #453118; }
  .testemunho { height:34px; border:1px solid #2e2113;
    background:linear-gradient(90deg,#8a6a44 0 22%,#c9a86a 22% 45%,#a9744f 45% 68%,#6e6257 68% 100%); }
  .testemunho.alta { background:linear-gradient(90deg,#8a6a44 0 18%,#a33327 18% 62%,#6e2018 62% 100%); }
  .testemunho.media { background:linear-gradient(90deg,#c9a86a 0 25%,#c46a1e 25% 70%,#a9744f 70% 100%); }
  .testemunho.info { background:linear-gradient(90deg,#b9c4b2 0 30%,#3f5d50 30% 72%,#9a958a 72% 100%); }
  .etiqueta { background:#f7efdb; margin-top:7px; padding:7px 8px; transform:rotate(-.6deg);
    font-size:12px; line-height:1.5; }
  .etiqueta .cab { font-family:ui-monospace,Menlo,Consolas,monospace; font-size:11.5px;
    color:#7a3f21; border-bottom:1px dashed #c9b98f; padding-bottom:3px; margin-bottom:4px; }
  .caixa h3 { color:#f4ecd9; font-size:16px; margin:16px 0 8px; }
  .ficha { background:#f7efdb; border-left:6px solid #3f5d50; padding:8px 10px; margin:0 0 8px;
    transform:rotate(.4deg); }
  .ficha code { font-family:ui-monospace,Menlo,Consolas,monospace; font-size:12px;
    display:block; word-break:break-word; }
  .ficha span { font-size:12.5px; color:#6b5d49; }
  .vazio { color:#e0cda6; font-style:italic; }
  @media (max-width: 560px) { .grade { grid-template-columns:1fr; } }
</style>
</head>
<body>
<div class="canteiro">

  <section class="folha">
    <h1>ARA 438 — Sonda</h1>
    <p class="slogan">A consulta, sondada até o fundo</p>
    <label for="log">Folha de campo — log e/ou EXPLAIN</label>
    <textarea id="log" spellcheck="false"><!--LOG_EXEMPLO--></textarea>
    <button class="botao-perfurar" id="perfurar">Perfurar até o fundo</button>
    <p class="nota">Cole linhas de log com SELECT/INSERT/UPDATE/DELETE (com
    <code>duration: … ms</code>, se houver) e/ou a saída de um EXPLAIN do
    PostgreSQL ou do MySQL. A Sonda <b>nunca conecta em banco</b> nem executa
    SQL: lê só este texto, aqui em 127.0.0.1. Achados são heurísticas e
    índices são sugestões — valide com EXPLAIN antes/depois.</p>
  </section>

  <section class="torre">
    <svg class="derrick" viewBox="0 0 300 230" role="img" aria-label="Torre de perfuração">
      <g stroke="#2c2c30" stroke-width="7" stroke-linecap="round">
        <line x1="150" y1="18" x2="52" y2="222"/>
        <line x1="150" y1="18" x2="248" y2="222"/>
        <line x1="104" y1="118" x2="196" y2="118"/>
        <line x1="78" y1="172" x2="222" y2="172"/>
      </g>
      <g stroke="#4a4a52" stroke-width="4">
        <line x1="124" y1="70" x2="196" y2="118"/>
        <line x1="176" y1="70" x2="104" y2="118"/>
        <line x1="104" y1="118" x2="222" y2="172"/>
        <line x1="196" y1="118" x2="78" y2="172"/>
        <line x1="78" y1="172" x2="248" y2="222"/>
        <line x1="222" y1="172" x2="52" y2="222"/>
      </g>
      <circle cx="150" cy="26" r="15" fill="#a33327" stroke="#2c2c30" stroke-width="5"/>
      <line x1="150" y1="41" x2="150" y2="222" stroke="#2c2c30" stroke-width="3" stroke-dasharray="7 5"/>
      <rect x="128" y="96" width="44" height="30" fill="#e8b64c" stroke="#2c2c30" stroke-width="4"/>
      <rect x="30" y="218" width="240" height="10" fill="#543d22"/>
    </svg>
    <div class="placa" id="placa">aguardando a primeira perfuração…</div>
    <div class="subsolo" id="subsolo">
      <div class="camada c-solo">solo <span class="prof">0 m</span></div>
      <div class="camada c-areia">areia <span class="prof">−180 m</span></div>
      <div class="camada c-argila">argila <span class="prof">−380 m</span></div>
      <div class="camada c-arenito">arenito <span class="prof">−580 m</span></div>
      <div class="camada c-folhelho">folhelho <span class="prof">−780 m</span></div>
      <div class="camada c-calcario">calcário <span class="prof">−980 m</span></div>
      <div class="furo"></div>
      <div class="haste" id="haste"></div>
      <div class="broca" id="broca"></div>
      <div class="leitura" id="leitura">broca a −0 m</div>
    </div>
    <div class="perfil">
      <h2>Gráfico de profundidade — formas por ocorrências</h2>
      <div id="grafico"><p class="vazio" style="color:#6b5d49">Perfure para desenhar o perfil.</p></div>
    </div>
  </section>

  <section class="caixa">
    <h2>Caixa de testemunho</h2>
    <p class="sub">cada amostra é um achado, etiquetado com a profundidade</p>
    <div class="grade" id="amostras"><p class="vazio">Nenhuma amostra ainda.</p></div>
    <h3>Fichas de índices sugeridos</h3>
    <div id="indices"><p class="vazio">Nenhuma ficha ainda.</p></div>
  </section>

</div>
<script>
"use strict";
function escapar(t){return String(t).replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;").replace(/"/g,"&quot;");}
function ms(v){return (Math.round(v*10)/10).toLocaleString("pt-BR",{minimumFractionDigits:1})+" ms";}
function inteiro(v){return Number(v).toLocaleString("pt-BR");}

function desenharGrafico(formas){
  var el=document.getElementById("grafico");
  if(!formas.length){el.innerHTML='<p style="color:#6b5d49;font-style:italic">Sem formas para desenhar.</p>';return;}
  var max=1; formas.forEach(function(f){max=Math.max(max,f.ocorrencias);});
  var altura=formas.length*30+16, partes=[];
  partes.push('<svg viewBox="0 0 400 '+altura+'" role="img" aria-label="Gráfico de profundidade das formas">');
  // faixas das camadas ao fundo do gráfico
  var cores=["#8a6a44","#c9a86a","#a9744f","#b98d5e","#6e6257","#9a958a"];
  for(var i=0;i<cores.length;i++){
    partes.push('<rect x="150" y="'+(8+i*(altura-16)/6)+'" width="200" height="'+((altura-16)/6)+'" fill="'+cores[i]+'" opacity="0.45"/>');
  }
  formas.forEach(function(f,i){
    var y=12+i*30, largura=Math.max(8,(f.ocorrencias/max)*190);
    var cor=f.ocorrencias>=10?"#a33327":(f.ocorrencias>=5?"#c46a1e":(f.ocorrencias>=3?"#8a6d1f":"#3f5d50"));
    var rotulo=f.forma.length>26?f.forma.slice(0,25)+"…":f.forma;
    partes.push('<text x="146" y="'+(y+13)+'" text-anchor="end" font-family="monospace" font-size="9.5" fill="#4c3f2e">'+escapar(rotulo)+'</text>');
    partes.push('<rect x="152" y="'+y+'" width="'+largura+'" height="16" fill="'+cor+'" stroke="#33291d"/>');
    partes.push('<text x="'+(158+largura)+'" y="'+(y+13)+'" font-family="monospace" font-size="11" fill="#33291d">'+f.ocorrencias+"× · "+escapar(ms(f.duracao_total_ms))+'</text>');
  });
  partes.push("</svg>");
  el.innerHTML=partes.join("");
}

function mostrar(d){
  var r=d.resumo;
  document.getElementById("placa").innerHTML=
    "<b>"+r.consultas+"</b> consultas · <b>"+r.formas+"</b> formas · <b>"+r.formas_n_mais_um+"</b> em N+1 provável<br>"+
    r.seq_scans+" Seq Scan · "+r.full_scans+" ALL · "+r.index_scans+" Index Scan · "+r.filesorts+" filesort · "+r.sorts+" Sort<br>"+
    "tempo somado <b>"+escapar(ms(r.duracao_total_ms))+"</b> · mais lenta "+escapar(ms(r.duracao_max_ms))+" · até "+inteiro(r.linhas_examinadas_max)+" linhas<br>"+
    "achados: "+r.alta+" alta · "+r.media+" média · "+r.info+" info · "+r.indices+" índice(s) sugerido(s)";
  var pct=Math.min(94,Math.max(4,(r.profundidade_maxima_m/1200)*100));
  document.getElementById("haste").style.height=pct+"%";
  document.getElementById("broca").style.top="calc("+pct+"% - 2px)";
  document.getElementById("leitura").textContent="broca a −"+inteiro(r.profundidade_maxima_m)+" m";
  desenharGrafico(d.formas);
  var amostras=document.getElementById("amostras");
  if(!d.achados.length){amostras.innerHTML='<p class="vazio">Rocha limpa: nenhum achado.</p>';}
  else{
    amostras.innerHTML=d.achados.map(function(a){
      var onde=a.linha?("linha "+a.linha):"geral";
      return '<div class="amostra"><div class="testemunho '+escapar(a.severidade)+'"></div>'+
        '<div class="etiqueta"><div class="cab">−'+inteiro(a.profundidade_m)+' m · '+escapar(a.severidade)+
        ' · '+escapar(a.tipo)+' · '+escapar(onde)+'</div>'+escapar(a.mensagem)+'</div></div>';
    }).join("");
  }
  var indices=document.getElementById("indices");
  if(!d.indices.length){indices.innerHTML='<p class="vazio">Nenhum índice sugerido a partir deste texto.</p>';}
  else{
    indices.innerHTML=d.indices.map(function(i){
      return '<div class="ficha"><code>'+escapar(i.ddl)+'</code><span>'+escapar(i.motivo)+'</span></div>';
    }).join("");
  }
}

function perfurar(){
  var texto=document.getElementById("log").value;
  fetch("/api/sondar",{method:"POST",headers:{"Content-Type":"application/json"},
    body:JSON.stringify({texto:texto})})
    .then(function(resp){return resp.json();})
    .then(function(d){
      if(!d.ok){document.getElementById("placa").textContent="erro: "+(d.erro||"resposta inesperada");return;}
      mostrar(d);
    })
    .catch(function(e){document.getElementById("placa").textContent="erro ao sondar: "+e;});
}
document.getElementById("perfurar").addEventListener("click",perfurar);
perfurar();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn rotas_e_status() {
        assert_eq!(tratar("GET", "/", "").status, 200);
        assert!(tratar("GET", "/", "").corpo.contains("torre"));
        assert!(tratar("GET", "/", "").corpo.contains("Caixa de testemunho"));
        assert_eq!(tratar("GET", "/api/saude", "").status, 200);
        assert_eq!(tratar("GET", "/api/exemplo", "").status, 200);
        assert_eq!(
            tratar("POST", "/api/sondar", "{\"texto\":\"SELECT 1\"}").status,
            200
        );
        assert_eq!(tratar("POST", "/api/sondar", "não é json").status, 400);
        assert_eq!(tratar("POST", "/api/sondar", "{}").status, 400);
        assert_eq!(tratar("GET", "/nada", "").status, 404);
        assert_eq!(tratar("DELETE", "/api/saude", "").status, 405);
        assert_eq!(tratar("GET", "/api/sondar", "").status, 405);
    }

    #[test]
    fn exemplo_via_api() {
        let resposta = tratar("GET", "/api/exemplo", "");
        let documento = analisar(&resposta.corpo).unwrap();
        let resumo = documento.campo("resumo").unwrap();
        assert_eq!(resumo.campo("consultas"), Some(&Valor::inteiro(24)));
        assert_eq!(resumo.campo("formas_n_mais_um"), Some(&Valor::inteiro(1)));
        assert!(documento
            .campo("texto_exemplo")
            .and_then(|v| v.como_texto())
            .unwrap()
            .contains("itens_pedido"));
    }
}
