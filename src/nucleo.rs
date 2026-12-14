//! Núcleo do ARA 438 — Sonda.
//!
//! Lê *texto* de logs de consultas e de saídas de `EXPLAIN` (PostgreSQL e
//! MySQL, nos formatos mais comuns) e devolve uma sondagem: formas de
//! consulta agrupadas, N+1 provável, varreduras completas (`Seq Scan` /
//! tipo `ALL`), ordenações caras (`filesort`, nó `Sort`, tabela
//! temporária) e índices sugeridos a partir de `WHERE`/`JOIN`/`ORDER BY`.
//!
//! Nada aqui conecta em banco de dados, executa SQL ou lê arquivos: é
//! leitura de texto e conta, 100% local. Todas as conclusões são
//! heurísticas — sugestão não é ordem (veja o README).

use std::collections::BTreeMap;

/// Uma consulta extraída do log.
#[derive(Debug, Clone, PartialEq)]
pub struct Consulta {
    pub linha: usize,
    pub original: String,
    /// Forma normalizada: literais e números viram `?`, caixa baixa.
    pub forma: String,
    pub comando: String,
    pub tabelas: Vec<String>,
    pub duracao_ms: Option<f64>,
}

/// Consultas com a mesma forma, agrupadas.
#[derive(Debug, Clone, PartialEq)]
pub struct Forma {
    pub forma: String,
    pub ocorrencias: usize,
    pub primeira_linha: usize,
    pub linhas: Vec<usize>,
    pub duracao_total_ms: f64,
    pub duracao_max_ms: f64,
    pub exemplo: String,
    pub tabelas: Vec<String>,
}

/// Um achado da sondagem (uma amostra do testemunho).
#[derive(Debug, Clone, PartialEq)]
pub struct Achado {
    /// `"alta"`, `"media"` ou `"info"`.
    pub severidade: &'static str,
    pub tipo: &'static str,
    pub linha: Option<usize>,
    pub mensagem: String,
    /// Profundidade ilustrativa da amostra, em metros (severidade maior,
    /// amostra mais funda). É metáfora da interface, não medição.
    pub profundidade_m: u32,
}

/// Um índice sugerido a partir das colunas observadas.
#[derive(Debug, Clone, PartialEq)]
pub struct IndiceSugerido {
    pub tabela: String,
    pub colunas: Vec<String>,
    pub ddl: String,
    pub motivo: String,
    /// Em quantas consultas/explains o padrão apareceu.
    pub suporte: usize,
}

/// Resultado completo da sondagem de um texto.
#[derive(Debug, Clone, PartialEq)]
pub struct Sondagem {
    pub consultas: Vec<Consulta>,
    pub formas: Vec<Forma>,
    pub achados: Vec<Achado>,
    pub indices: Vec<IndiceSugerido>,
    pub linhas_explain: usize,
    pub seq_scans: usize,
    pub full_scans: usize,
    pub index_scans: usize,
    pub filesorts: usize,
    pub sorts: usize,
    pub temporarios: usize,
    pub linhas_examinadas_max: u64,
}

impl Sondagem {
    pub fn contar(&self, severidade: &str) -> usize {
        self.achados
            .iter()
            .filter(|a| a.severidade == severidade)
            .count()
    }
    pub fn contar_tipo(&self, tipo: &str) -> usize {
        self.achados.iter().filter(|a| a.tipo == tipo).count()
    }
    /// Formas repetidas o bastante para cheirar a N+1 (>= 5 ocorrências).
    pub fn formas_n_mais_um(&self) -> usize {
        self.formas.iter().filter(|f| f.ocorrencias >= 5).count()
    }
    pub fn duracao_total_ms(&self) -> f64 {
        self.consultas.iter().filter_map(|c| c.duracao_ms).sum()
    }
    pub fn duracao_max_ms(&self) -> f64 {
        self.consultas
            .iter()
            .filter_map(|c| c.duracao_ms)
            .fold(0.0, f64::max)
    }
    pub fn com_duracao(&self) -> usize {
        self.consultas
            .iter()
            .filter(|c| c.duracao_ms.is_some())
            .count()
    }
    pub fn profundidade_maxima_m(&self) -> u32 {
        self.achados
            .iter()
            .map(|a| a.profundidade_m)
            .max()
            .unwrap_or(0)
    }
}

/// Inteiro com separador de milhar em pt-BR: 184203 -> "184.203".
pub fn inteiro_pt(n: u64) -> String {
    let texto = n.to_string();
    let mut saida = String::new();
    for (i, c) in texto.chars().enumerate() {
        if i > 0 && (texto.len() - i) % 3 == 0 {
            saida.push('.');
        }
        saida.push(c);
    }
    saida
}

/// Milissegundos em pt-BR com uma casa: 842.5 -> "842,5 ms".
pub fn ms_pt(ms: f64) -> String {
    if ms == 0.0 {
        "0,0 ms".to_string()
    } else if ms >= 1000.0 {
        format!("{} ms", inteiro_pt(ms.round() as u64))
    } else {
        format!("{:.1} ms", ms).replace('.', ",")
    }
}

// ---------------------------------------------------------------------------
// Normalização da forma da consulta
// ---------------------------------------------------------------------------

/// Normaliza uma consulta para agrupar repetições: literais de texto,
/// números e parâmetros posicionais (`$1`) viram `?`; `IN (?, ?, ?)`
/// colapsa para `in (?)`; caixa baixa e espaços únicos.
pub fn forma_normalizada(sql: &str) -> String {
    let chars: Vec<char> = sql.chars().collect();
    let mut saida = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\'' => {
                // Literal de texto, com '' como escape.
                i += 1;
                while i < chars.len() {
                    if chars[i] == '\'' {
                        if chars.get(i + 1) == Some(&'\'') {
                            i += 2;
                        } else {
                            i += 1;
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                saida.push('?');
            }
            '"' | '`' => {
                // Identificador entre aspas: mantém o conteúdo, sem aspas.
                let fecha = c;
                i += 1;
                while i < chars.len() && chars[i] != fecha {
                    saida.push(chars[i].to_ascii_lowercase());
                    i += 1;
                }
                i += 1; // fecha
            }
            '$' if chars
                .get(i + 1)
                .map(|d| d.is_ascii_digit())
                .unwrap_or(false) =>
            {
                while i < chars.len() && (chars[i] == '$' || chars[i].is_ascii_digit()) {
                    i += 1;
                }
                saida.push('?');
            }
            c if c.is_ascii_digit()
                && !saida
                    .chars()
                    .last()
                    .map(|a| a.is_alphanumeric() || a == '_')
                    .unwrap_or(false) =>
            {
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                saida.push('?');
            }
            c => {
                saida.push(c.to_ascii_lowercase());
                i += 1;
            }
        }
    }
    // Espaços únicos e pontuação colada.
    let mut limpa = String::new();
    for palavra in saida.split_whitespace() {
        if !limpa.is_empty() {
            limpa.push(' ');
        }
        limpa.push_str(palavra);
    }
    let limpa = limpa
        .replace(" ,", ",")
        .replace("( ", "(")
        .replace(" )", ")");
    // in (?, ?, ...) -> in (?)
    let mut resultado = limpa;
    loop {
        let mut trocou = false;
        if let Some(pos) = resultado.find("in (?") {
            if let Some(fim_rel) = resultado[pos..].find(')') {
                let trecho = &resultado[pos..pos + fim_rel + 1];
                if trecho != "in (?)"
                    && trecho
                        .chars()
                        .all(|c| matches!(c, 'i' | 'n' | ' ' | '(' | ')' | '?' | ','))
                {
                    resultado = format!(
                        "{}in (?){}",
                        &resultado[..pos],
                        &resultado[pos + fim_rel + 1..]
                    );
                    trocou = true;
                }
            }
        }
        if !trocou {
            break;
        }
    }
    resultado.trim_end_matches(';').trim().to_string()
}

// ---------------------------------------------------------------------------
// Tokenização simples de SQL
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Ident(String),
    Simbolo(String),
    Parametro,
}

fn tokenizar(sql: &str) -> Vec<Token> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '\'' {
            i += 1;
            while i < chars.len() {
                if chars[i] == '\'' && chars.get(i + 1) != Some(&'\'') {
                    i += 1;
                    break;
                }
                i += if chars[i] == '\'' { 2 } else { 1 };
            }
            tokens.push(Token::Parametro);
        } else if c == '"' || c == '`' {
            let fecha = c;
            i += 1;
            let mut nome = String::new();
            while i < chars.len() && chars[i] != fecha {
                nome.push(chars[i].to_ascii_lowercase());
                i += 1;
            }
            i += 1;
            tokens.push(Token::Ident(nome));
        } else if c.is_alphabetic() || c == '_' {
            let mut nome = String::new();
            while i < chars.len()
                && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                nome.push(chars[i].to_ascii_lowercase());
                i += 1;
            }
            tokens.push(Token::Ident(nome.trim_end_matches('.').to_string()));
        } else if c.is_ascii_digit()
            || (c == '$'
                && chars
                    .get(i + 1)
                    .map(|d| d.is_ascii_digit())
                    .unwrap_or(false))
        {
            while i < chars.len()
                && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == '$')
            {
                i += 1;
            }
            tokens.push(Token::Parametro);
        } else if c == '?' {
            tokens.push(Token::Parametro);
            i += 1;
        } else {
            // Símbolos de dois caracteres primeiro.
            let dois: String = chars[i..(i + 2).min(chars.len())].iter().collect();
            if ["<=", ">=", "<>", "!=", "::"].contains(&dois.as_str()) {
                tokens.push(Token::Simbolo(dois));
                i += 2;
            } else {
                tokens.push(Token::Simbolo(c.to_string()));
                i += 1;
            }
        }
    }
    tokens
}

fn ident_em(tokens: &[Token], i: usize) -> Option<&str> {
    match tokens.get(i) {
        Some(Token::Ident(s)) => Some(s.as_str()),
        _ => None,
    }
}

const PALAVRAS_RESERVADAS: &[&str] = &[
    "select",
    "from",
    "where",
    "join",
    "on",
    "group",
    "order",
    "by",
    "limit",
    "offset",
    "having",
    "union",
    "left",
    "right",
    "inner",
    "outer",
    "cross",
    "full",
    "and",
    "or",
    "not",
    "null",
    "true",
    "false",
    "as",
    "asc",
    "desc",
    "distinct",
    "set",
    "values",
    "into",
    "update",
    "delete",
    "insert",
    "returning",
    "between",
    "like",
    "ilike",
    "in",
    "is",
    "exists",
    "case",
    "when",
    "then",
    "else",
    "end",
    "nulls",
    "first",
    "last",
];

fn eh_reservada(s: &str) -> bool {
    PALAVRAS_RESERVADAS.contains(&s)
}

/// Tabelas e apelidos: (tabela, apelido). O apelido é a própria tabela
/// quando não há alias.
fn tabelas_e_apelidos(tokens: &[Token]) -> Vec<(String, String)> {
    let mut pares: Vec<(String, String)> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let palavra = ident_em(tokens, i).unwrap_or("");
        if ["from", "join", "update", "into"].contains(&palavra) {
            if let Some(bruta) = ident_em(tokens, i + 1) {
                if !eh_reservada(bruta) {
                    let tabela = bruta.rsplit('.').next().unwrap_or(bruta).to_string();
                    let mut apelido = tabela.clone();
                    let mut j = i + 2;
                    if ident_em(tokens, j) == Some("as") {
                        j += 1;
                    }
                    if let Some(alias) = ident_em(tokens, j) {
                        if !eh_reservada(alias) && !alias.contains('.') {
                            apelido = alias.to_string();
                        }
                    }
                    if !pares.iter().any(|(t, a)| t == &tabela && a == &apelido) {
                        pares.push((tabela, apelido));
                    }
                }
            }
        }
        i += 1;
    }
    pares
}

fn resolver_tabela(
    coluna_qualificada: &str,
    pares: &[(String, String)],
) -> Option<(String, String)> {
    // Devolve (tabela, coluna).
    if let Some((qualificador, coluna)) = coluna_qualificada.rsplit_once('.') {
        let qualificador = qualificador.rsplit('.').next().unwrap_or(qualificador);
        for (tabela, apelido) in pares {
            if apelido == qualificador || tabela == qualificador {
                return Some((tabela.clone(), coluna.to_string()));
            }
        }
        // Qualificador desconhecido: usa ele mesmo como tabela presumida.
        return Some((qualificador.to_string(), coluna.to_string()));
    }
    pares
        .first()
        .map(|(tabela, _)| (tabela.clone(), coluna_qualificada.to_string()))
}

/// Trecho de tokens entre uma palavra-chave inicial e as de corte.
fn trecho<'a>(tokens: &'a [Token], inicio: &[&str], cortes: &[&str]) -> &'a [Token] {
    let mut comeco = None;
    let mut i = 0;
    while i < tokens.len() {
        if inicio.len() == 1 && ident_em(tokens, i) == Some(inicio[0]) {
            comeco = Some(i + 1);
            break;
        }
        if inicio.len() == 2
            && ident_em(tokens, i) == Some(inicio[0])
            && ident_em(tokens, i + 1) == Some(inicio[1])
        {
            comeco = Some(i + 2);
            break;
        }
        i += 1;
    }
    let Some(comeco) = comeco else { return &[] };
    let mut fim = tokens.len();
    let mut j = comeco;
    while j < tokens.len() {
        if let Some(palavra) = ident_em(tokens, j) {
            if cortes.contains(&palavra) {
                fim = j;
                break;
            }
        }
        j += 1;
    }
    &tokens[comeco..fim]
}

#[derive(Debug, Default)]
struct ColunasDaConsulta {
    /// (tabela, coluna) em igualdade/faixa no WHERE, em ordem.
    filtro: Vec<(String, String)>,
    /// (tabela, coluna) dos dois lados de JOIN ... ON a = b.
    juncao: Vec<(String, String)>,
    /// (tabela, coluna) do ORDER BY simples.
    ordem: Vec<(String, String)>,
    /// (tabela, coluna) do GROUP BY simples.
    grupo: Vec<(String, String)>,
    /// (função, tabela, coluna) com função aplicada à coluna no WHERE.
    funcoes: Vec<(String, String, String)>,
    /// (tabela, coluna) com LIKE começando por % (índice comum não ajuda).
    like_inicial: Vec<(String, String)>,
}

fn empurrar_unico<T: PartialEq>(lista: &mut Vec<T>, item: T) {
    if !lista.contains(&item) {
        lista.push(item);
    }
}

fn colunas_da_consulta(original: &str) -> ColunasDaConsulta {
    let tokens = tokenizar(original);
    let pares = tabelas_e_apelidos(&tokens);
    let mut colunas = ColunasDaConsulta::default();

    // WHERE
    let onde = trecho(
        &tokens,
        &["where"],
        &["group", "order", "limit", "having", "union", "returning"],
    );
    let operadores = ["=", "<", ">", "<=", ">=", "<>", "!="];
    let mut i = 0;
    while i < onde.len() {
        if let Some(nome) = ident_em(onde, i) {
            // função(coluna) <op> ...
            if onde.get(i + 1) == Some(&Token::Simbolo("(".to_string())) {
                if let Some(interna) = ident_em(onde, i + 2) {
                    let depois = onde.get(i + 4);
                    let tem_operador = matches!(depois, Some(Token::Simbolo(s)) if operadores.contains(&s.as_str()))
                        || matches!(
                            ident_em(onde, i + 4),
                            Some("like" | "ilike" | "in" | "between" | "is")
                        );
                    if tem_operador && !eh_reservada(interna) {
                        if let Some((tabela, coluna)) = resolver_tabela(interna, &pares) {
                            empurrar_unico(
                                &mut colunas.funcoes,
                                (nome.to_string(), tabela, coluna),
                            );
                        }
                    }
                }
                i += 1;
                continue;
            }
            if !eh_reservada(nome) {
                let proximo_simbolo = match onde.get(i + 1) {
                    Some(Token::Simbolo(s)) => Some(s.as_str()),
                    _ => None,
                };
                let proxima_palavra = ident_em(onde, i + 1);
                let eh_condicao = proximo_simbolo
                    .map(|s| operadores.contains(&s))
                    .unwrap_or(false)
                    || matches!(
                        proxima_palavra,
                        Some("like" | "ilike" | "in" | "between" | "is")
                    );
                if eh_condicao {
                    if let Some((tabela, coluna)) = resolver_tabela(nome, &pares) {
                        // LIKE '%...' no texto original?
                        if matches!(proxima_palavra, Some("like" | "ilike")) {
                            let minusculo = original.to_lowercase();
                            if minusculo.contains("like '%") || minusculo.contains("ilike '%") {
                                empurrar_unico(
                                    &mut colunas.like_inicial,
                                    (tabela.clone(), coluna.clone()),
                                );
                            }
                        }
                        empurrar_unico(&mut colunas.filtro, (tabela, coluna));
                    }
                }
            }
        }
        i += 1;
    }

    // JOIN ... ON a.col = b.col (todos os ON)
    let mut i = 0;
    while i + 3 < tokens.len() {
        if ident_em(&tokens, i) == Some("on") {
            if let (Some(esq), Some(Token::Simbolo(sinal)), Some(dir)) = (
                ident_em(&tokens, i + 1),
                tokens.get(i + 2),
                ident_em(&tokens, i + 3),
            ) {
                if sinal == "=" {
                    for lado in [esq, dir] {
                        if let Some((tabela, coluna)) = resolver_tabela(lado, &pares) {
                            empurrar_unico(&mut colunas.juncao, (tabela, coluna));
                        }
                    }
                }
            }
        }
        i += 1;
    }

    // ORDER BY / GROUP BY simples
    for (inicio, destino) in [(vec!["order", "by"], 0usize), (vec!["group", "by"], 1usize)] {
        let parte = trecho(&tokens, &inicio, &["limit", "having", "union", "offset"]);
        let mut i = 0;
        let mut profundidade = 0usize;
        while i < parte.len() {
            match parte.get(i) {
                Some(Token::Simbolo(s)) if s == "(" => profundidade += 1,
                Some(Token::Simbolo(s)) if s == ")" => {
                    profundidade = profundidade.saturating_sub(1)
                }
                _ => {}
            }
            if profundidade == 0 {
                if let Some(nome) = ident_em(parte, i) {
                    let eh_funcao = parte.get(i + 1) == Some(&Token::Simbolo("(".to_string()));
                    if !eh_reservada(nome) && !eh_funcao {
                        if let Some(par) = resolver_tabela(nome, &pares) {
                            if destino == 0 {
                                empurrar_unico(&mut colunas.ordem, par);
                            } else {
                                empurrar_unico(&mut colunas.grupo, par);
                            }
                        }
                    }
                }
            }
            i += 1;
        }
    }
    colunas
}

// ---------------------------------------------------------------------------
// Extração de consultas e de linhas de EXPLAIN
// ---------------------------------------------------------------------------

fn inicio_de_consulta(linha: &str) -> Option<usize> {
    let minuscula = linha.to_lowercase();
    let bytes = minuscula.as_bytes();
    let mut melhor: Option<usize> = None;
    for comando in ["select", "insert", "update", "delete"] {
        let mut busca = 0;
        while let Some(rel) = minuscula[busca..].find(comando) {
            let pos = busca + rel;
            let antes_ok =
                pos == 0 || !(bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
            let depois = pos + comando.len();
            let depois_ok = depois >= bytes.len()
                || !(bytes[depois].is_ascii_alphanumeric() || bytes[depois] == b'_');
            if antes_ok && depois_ok {
                melhor = Some(match melhor {
                    Some(atual) => atual.min(pos),
                    None => pos,
                });
                break;
            }
            busca = pos + comando.len();
        }
    }
    melhor
}

/// Duração em ms citada num trecho de log: "duration: 12.3 ms",
/// "took 45 ms", "[12 ms]", "tempo=3,5 ms" (vírgula decimal aceita).
fn duracao_no_trecho(trecho: &str) -> Option<f64> {
    let minusculo = trecho.to_lowercase();
    for marcador in [
        "duration:",
        "duration=",
        "took ",
        "tempo:",
        "tempo=",
        "elapsed:",
    ] {
        if let Some(pos) = minusculo.find(marcador) {
            let resto = &minusculo[pos + marcador.len()..];
            if let Some(ms) = numero_antes_de_ms(resto) {
                return Some(ms);
            }
        }
    }
    // "[123 ms]" ou "(123 ms)"
    if let Some(pos) = minusculo.find(" ms") {
        let antes = &minusculo[..pos];
        let numero: String = antes
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if antes.trim_end().ends_with(&numero)
            && (antes[..antes.len() - numero.len()].ends_with('[')
                || antes[..antes.len() - numero.len()].ends_with('('))
        {
            return numero.replace(',', ".").parse().ok();
        }
    }
    None
}

fn numero_antes_de_ms(resto: &str) -> Option<f64> {
    let limpo = resto.trim_start();
    let numero: String = limpo
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    if numero.is_empty() {
        return None;
    }
    numero.replace(',', ".").parse().ok()
}

/// Número depois de um marcador: "rows=184203", "rows: 98231".
fn numero_apos(texto: &str, marcador: &str) -> Option<u64> {
    let minusculo = texto.to_lowercase();
    let pos = minusculo.find(marcador)? + marcador.len();
    let resto = minusculo[pos..].trim_start();
    let numero: String = resto
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',')
        .collect();
    // rows=184203.00 não é esperado; corta na parte inteira.
    let inteiro = numero.split(['.', ',']).next().unwrap_or("");
    inteiro.parse().ok()
}

#[derive(Default)]
struct ExplainBruto {
    linhas: usize,
    seq_scans: Vec<(usize, String, u64)>, // linha, tabela, linhas estimadas
    full_scans: Vec<(usize, String, u64)>,
    index_scans: Vec<(usize, String)>,
    filesorts: Vec<usize>,
    sorts: Vec<(usize, u64)>,
    temporarios: Vec<usize>,
    filtros: Vec<(usize, Vec<String>)>, // linha, colunas do Filter:
    linhas_examinadas_max: u64,
}

fn tabela_apos_on(linha: &str) -> String {
    let minuscula = linha.to_lowercase();
    if let Some(pos) = minuscula.find(" on ") {
        let resto = linha[pos + 4..].trim_start();
        let nome: String = resto
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        if !nome.is_empty() {
            return nome.rsplit('.').next().unwrap_or(&nome).to_lowercase();
        }
    }
    "?".to_string()
}

fn analisar_linha_explain(linha_texto: &str, numero: usize, explain: &mut ExplainBruto) -> bool {
    let aparada = linha_texto.trim().trim_start_matches(['|', '-', '>', ' ']);
    let minuscula = aparada.to_lowercase();
    let mut eh_explain = false;

    if minuscula.contains("seq scan on ") {
        let linhas = numero_apos(aparada, "rows=").unwrap_or(0);
        explain
            .seq_scans
            .push((numero, tabela_apos_on(aparada), linhas));
        explain.linhas_examinadas_max = explain.linhas_examinadas_max.max(linhas);
        eh_explain = true;
    }
    if minuscula.contains("index scan") || minuscula.contains("index only scan") {
        explain.index_scans.push((numero, tabela_apos_on(aparada)));
        eh_explain = true;
    }
    if minuscula.contains("bitmap heap scan") || minuscula.contains("bitmap index scan") {
        eh_explain = true;
    }
    if minuscula.starts_with("sort") && minuscula.contains("cost=") {
        let linhas = numero_apos(aparada, "rows=").unwrap_or(0);
        explain.sorts.push((numero, linhas));
        eh_explain = true;
    }
    if minuscula.contains("using filesort") {
        explain.filesorts.push(numero);
        eh_explain = true;
    }
    if minuscula.contains("using temporary") {
        explain.temporarios.push(numero);
        eh_explain = true;
    }
    if minuscula.starts_with("filter:") {
        // Filter: ((status)::text = 'pendente'::text)
        let tokens = tokenizar(aparada);
        let mut colunas = Vec::new();
        let mut i = 0;
        while i < tokens.len() {
            if let Some(nome) = ident_em(&tokens, i) {
                let proximo = match tokens.get(i + 1) {
                    Some(Token::Simbolo(s)) => Some(s.as_str()),
                    _ => None,
                };
                // ((status)::text = 'x') ou status::text = 'x': a coluna
                // é status; o tipo do cast (::text) não é coluna.
                let operador = |j: usize| {
                    matches!(
                        tokens.get(j),
                        Some(Token::Simbolo(s)) if matches!(s.as_str(), "=" | "<" | ">" | "<=" | ">=")
                    )
                };
                let cast_com_operador = (proximo == Some("::") && operador(i + 3))
                    || (proximo == Some(")")
                        && matches!(tokens.get(i + 2), Some(Token::Simbolo(s)) if s == "::")
                        && operador(i + 4));
                if (matches!(proximo, Some("=" | "<" | ">" | "<=" | ">=")) || cast_com_operador)
                    && !eh_reservada(nome)
                    && nome != "filter"
                {
                    let coluna = nome.rsplit('.').next().unwrap_or(nome).to_string();
                    empurrar_unico(&mut colunas, coluna);
                    if cast_com_operador {
                        i += 4; // pula )::tipo ou ::tipo=
                    }
                }
            }
            i += 1;
        }
        if !colunas.is_empty() {
            explain.filtros.push((numero, colunas));
        }
        eh_explain = true;
    }
    if minuscula.starts_with("rows removed by filter:") {
        if let Some(n) = numero_apos(aparada, "filter:") {
            explain.linhas_examinadas_max = explain.linhas_examinadas_max.max(n);
        }
        eh_explain = true;
    }
    // Linha tabular do MySQL: | 1 | SIMPLE | relatorios | ALL | ... | 98231 | Using filesort |
    if linha_texto.contains('|') {
        let celulas: Vec<&str> = linha_texto.split('|').map(|c| c.trim()).collect();
        // celulas[0] costuma ser vazia (antes do primeiro |).
        let uteis: Vec<&str> = celulas.iter().copied().filter(|c| !c.is_empty()).collect();
        if uteis.len() >= 5 {
            let tipo = uteis.get(3).copied().unwrap_or("");
            if tipo.eq_ignore_ascii_case("ALL") {
                let tabela = uteis.get(2).copied().unwrap_or("?").to_lowercase();
                let linhas = uteis
                    .iter()
                    .filter_map(|c| c.parse::<u64>().ok())
                    .max()
                    .unwrap_or(0);
                explain.full_scans.push((numero, tabela, linhas));
                explain.linhas_examinadas_max = explain.linhas_examinadas_max.max(linhas);
                eh_explain = true;
            }
        }
    }
    for prefixo in [
        "sort key:",
        "planning time:",
        "execution time:",
        "hash join",
        "nested loop",
        "merge join",
        "hash aggregate",
        "group aggregate",
        "limit  (cost=",
        "index cond:",
        "recheck cond:",
        "sort method:",
        "query plan",
    ] {
        if minuscula.starts_with(prefixo) {
            eh_explain = true;
        }
    }
    if eh_explain {
        explain.linhas += 1;
    }
    eh_explain
}

// ---------------------------------------------------------------------------
// Sondagem completa
// ---------------------------------------------------------------------------

struct CandidatoIndice {
    tabela: String,
    colunas: Vec<String>,
    suporte: usize,
    motivo_base: String,
}

fn sanear_identificador(texto: &str) -> String {
    texto
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

/// Sonda um texto de log/EXPLAIN. Determinística: mesma entrada, mesma saída.
pub fn sondar(texto: &str) -> Sondagem {
    let mut brutas: Vec<(usize, String, Option<f64>)> = Vec::new();
    let mut explain = ExplainBruto::default();
    let mut duracao_pendente: Option<f64> = None; // "# Query_time: 1.23" (s)

    let mut pendente: Option<(usize, String, Option<f64>)> = None;
    let fechar_pendente =
        |pendente: &mut Option<(usize, String, Option<f64>)>,
         brutas: &mut Vec<(usize, String, Option<f64>)>| {
            if let Some(item) = pendente.take() {
                brutas.push(item);
            }
        };

    for (indice, linha_bruta) in texto.lines().enumerate() {
        let numero = indice + 1;
        let linha = linha_bruta.trim_end();
        let aparada = linha.trim();
        if aparada.is_empty() {
            fechar_pendente(&mut pendente, &mut brutas);
            continue;
        }
        // Slow log do MySQL: "# Query_time: 2.345678  Lock_time: ..."
        let minuscula = aparada.to_lowercase();
        if minuscula.starts_with("# query_time:") {
            if let Some(segundos) = numero_antes_de_ms(&aparada["# Query_time:".len()..]) {
                duracao_pendente = Some(segundos * 1000.0);
            }
            continue;
        }
        if aparada.starts_with('#') && inicio_de_consulta(aparada).is_none() {
            continue; // comentário de log
        }

        // Linha de EXPLAIN fecha qualquer consulta pendente.
        let mut copia_explain_teste = ExplainBruto::default();
        // (testa sem registrar: só para decidir o fluxo; o registro real
        // acontece abaixo uma única vez)
        let parece_explain = analisar_linha_explain(linha, numero, &mut copia_explain_teste);
        if parece_explain && inicio_de_consulta(aparada).is_none() {
            fechar_pendente(&mut pendente, &mut brutas);
            analisar_linha_explain(linha, numero, &mut explain);
            continue;
        }

        if let Some(pos) = inicio_de_consulta(linha) {
            fechar_pendente(&mut pendente, &mut brutas);
            let sql = linha[pos..].trim().to_string();
            let duracao = duracao_no_trecho(&linha[..pos])
                .or_else(|| duracao_no_trecho(linha))
                .or(duracao_pendente.take());
            let terminada = sql.contains(';');
            pendente = Some((numero, sql, duracao));
            if terminada {
                fechar_pendente(&mut pendente, &mut brutas);
            }
            continue;
        }

        // Continuação de consulta em várias linhas.
        if let Some((_, sql, _)) = pendente.as_mut() {
            let primeira = minuscula.split_whitespace().next().unwrap_or("");
            let continua = linha.starts_with(char::is_whitespace)
                || [
                    "and", "or", "where", "join", "left", "right", "inner", "on", "group", "order",
                    "limit", "having", "set", "values", "from", "union",
                ]
                .contains(&primeira);
            if continua && !sql.contains(';') {
                sql.push(' ');
                sql.push_str(aparada);
                if aparada.contains(';') {
                    fechar_pendente(&mut pendente, &mut brutas);
                }
                continue;
            }
        }
        fechar_pendente(&mut pendente, &mut brutas);
    }
    fechar_pendente(&mut pendente, &mut brutas);

    // Consultas estruturadas.
    let mut consultas: Vec<Consulta> = Vec::new();
    for (linha, original, duracao) in brutas {
        let comando = original
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_uppercase();
        let tokens = tokenizar(&original);
        let tabelas: Vec<String> = tabelas_e_apelidos(&tokens)
            .into_iter()
            .map(|(tabela, _)| tabela)
            .collect();
        consultas.push(Consulta {
            linha,
            forma: forma_normalizada(&original),
            original,
            comando,
            tabelas,
            duracao_ms: duracao,
        });
    }

    // Formas agrupadas, mais repetidas primeiro (desempate pela forma).
    let mut mapa_formas: BTreeMap<String, Forma> = BTreeMap::new();
    for consulta in &consultas {
        let entrada = mapa_formas
            .entry(consulta.forma.clone())
            .or_insert_with(|| Forma {
                forma: consulta.forma.clone(),
                ocorrencias: 0,
                primeira_linha: consulta.linha,
                linhas: Vec::new(),
                duracao_total_ms: 0.0,
                duracao_max_ms: 0.0,
                exemplo: consulta.original.clone(),
                tabelas: consulta.tabelas.clone(),
            });
        entrada.ocorrencias += 1;
        entrada.linhas.push(consulta.linha);
        if let Some(ms) = consulta.duracao_ms {
            entrada.duracao_total_ms += ms;
            entrada.duracao_max_ms = entrada.duracao_max_ms.max(ms);
        }
    }
    let mut formas: Vec<Forma> = mapa_formas.into_values().collect();
    formas.sort_by(|a, b| {
        b.ocorrencias
            .cmp(&a.ocorrencias)
            .then(
                b.duracao_total_ms
                    .partial_cmp(&a.duracao_total_ms)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(a.forma.cmp(&b.forma))
    });

    // Índices candidatos.
    let mut candidatos: BTreeMap<String, CandidatoIndice> = BTreeMap::new();
    let propor = |candidatos: &mut BTreeMap<String, CandidatoIndice>,
                  tabela: &str,
                  colunas: Vec<String>,
                  motivo: &str| {
        if tabela == "?" || colunas.is_empty() {
            return;
        }
        // Chave primária presumida sozinha não precisa de índice novo.
        if colunas.len() == 1 && colunas[0] == "id" {
            return;
        }
        let chave = format!("{}({})", tabela, colunas.join(","));
        let entrada = candidatos.entry(chave).or_insert_with(|| CandidatoIndice {
            tabela: tabela.to_string(),
            colunas: colunas.clone(),
            suporte: 0,
            motivo_base: motivo.to_string(),
        });
        entrada.suporte += 1;
    };

    for consulta in &consultas {
        let colunas = colunas_da_consulta(&consulta.original);
        let like: Vec<(String, String)> = colunas.like_inicial.clone();
        // Filtro agrupado por tabela, na ordem em que aparece.
        let mut por_tabela: Vec<(String, Vec<String>)> = Vec::new();
        for (tabela, coluna) in &colunas.filtro {
            if like.contains(&(tabela.clone(), coluna.clone())) {
                continue; // LIKE '%x' não usa índice comum
            }
            if coluna == "id" {
                continue;
            }
            match por_tabela.iter_mut().find(|(t, _)| t == tabela) {
                Some((_, lista)) => empurrar_unico(lista, coluna.clone()),
                None => por_tabela.push((tabela.clone(), vec![coluna.clone()])),
            }
        }
        for (tabela, mut lista) in por_tabela {
            // ORDER BY da mesma tabela entra no fim do índice composto;
            // GROUP BY idem, quando ainda não está lá.
            for (tabela_ordem, coluna_ordem) in colunas.ordem.iter().chain(colunas.grupo.iter()) {
                if tabela_ordem == &tabela {
                    empurrar_unico(&mut lista, coluna_ordem.clone());
                }
            }
            propor(
                &mut candidatos,
                &tabela,
                lista,
                "colunas de WHERE (e ORDER BY/GROUP BY) observadas",
            );
        }
        // JOIN: chave estrangeira de cada lado (id presumido fica fora).
        for (tabela, coluna) in &colunas.juncao {
            if coluna != "id" {
                propor(
                    &mut candidatos,
                    tabela,
                    vec![coluna.clone()],
                    "coluna de JOIN (chave estrangeira presumida)",
                );
            }
        }
        // ORDER BY com LIMIT e sem filtro: índice evita ordenar tudo.
        if colunas.filtro.is_empty() {
            let minuscula = consulta.original.to_lowercase();
            if minuscula.contains(" limit ") || minuscula.contains(" limit\t") {
                for (tabela, coluna) in &colunas.ordem {
                    propor(
                        &mut candidatos,
                        tabela,
                        vec![coluna.clone()],
                        "ORDER BY com LIMIT sem filtro",
                    );
                }
            }
        }
        // Função na coluna: índice de expressão.
        for (funcao, tabela, coluna) in &colunas.funcoes {
            propor(
                &mut candidatos,
                tabela,
                vec![format!("{}({})", funcao, coluna)],
                "função aplicada à coluna no WHERE (índice de expressão)",
            );
        }
    }
    // Filtro do Seq Scan: a tabela varrida e as colunas do Filter:.
    for (linha_seq, tabela, _) in &explain.seq_scans {
        for (linha_filtro, colunas_filtro) in &explain.filtros {
            if linha_filtro > linha_seq && *linha_filtro <= linha_seq + 3 {
                let lista: Vec<String> = colunas_filtro
                    .iter()
                    .filter(|c| *c != "id")
                    .cloned()
                    .collect();
                propor(
                    &mut candidatos,
                    tabela,
                    lista,
                    "colunas do Filter: de um Seq Scan",
                );
            }
        }
    }

    // Remove candidato que é prefixo de outro da mesma tabela (redundante).
    let todos: Vec<CandidatoIndice> = candidatos.into_values().collect();
    let mut indices: Vec<IndiceSugerido> = Vec::new();
    for candidato in &todos {
        let redundante = todos.iter().any(|outro| {
            outro.tabela == candidato.tabela
                && outro.colunas.len() > candidato.colunas.len()
                && outro.colunas[..candidato.colunas.len()] == candidato.colunas[..]
        });
        if redundante {
            continue;
        }
        let nome = format!(
            "idx_{}_{}",
            sanear_identificador(&candidato.tabela),
            candidato
                .colunas
                .iter()
                .map(|c| sanear_identificador(c))
                .collect::<Vec<_>>()
                .join("_")
        );
        indices.push(IndiceSugerido {
            tabela: candidato.tabela.clone(),
            colunas: candidato.colunas.clone(),
            ddl: format!(
                "CREATE INDEX {} ON {} ({});",
                nome,
                candidato.tabela,
                candidato.colunas.join(", ")
            ),
            motivo: format!(
                "{} — padrão visto {} vez(es); valide com EXPLAIN antes/depois",
                candidato.motivo_base, candidato.suporte
            ),
            suporte: candidato.suporte,
        });
    }
    indices.sort_by(|a, b| {
        b.suporte
            .cmp(&a.suporte)
            .then(a.tabela.cmp(&b.tabela))
            .then(a.ddl.cmp(&b.ddl))
    });
    indices.truncate(12);

    // Achados.
    let mut achados: Vec<Achado> = Vec::new();
    let mut registrar =
        |severidade: &'static str, tipo: &'static str, linha: Option<usize>, mensagem: String| {
            achados.push(Achado {
                severidade,
                tipo,
                linha,
                mensagem,
                profundidade_m: 0, // preenchido no fim, por severidade
            });
        };

    if consultas.is_empty() && explain.linhas == 0 {
        registrar(
            "media",
            "sem-consultas",
            None,
            "Nenhuma consulta nem linha de EXPLAIN reconhecida no texto. Cole linhas de log com SELECT/INSERT/UPDATE/DELETE ou a saída de um EXPLAIN.".to_string(),
        );
    }

    for forma in &formas {
        if forma.ocorrencias >= 5 {
            registrar(
                if forma.ocorrencias >= 10 { "alta" } else { "media" },
                "n-mais-um",
                Some(forma.primeira_linha),
                format!(
                    "N+1 provável: a mesma forma repetiu {} vezes (linhas {}…), somando {}. Busque em lote (JOIN ou IN com os ids) em vez de uma consulta por item: {}",
                    forma.ocorrencias,
                    forma.linhas.iter().take(4).map(|l| l.to_string()).collect::<Vec<_>>().join(", "),
                    ms_pt(forma.duracao_total_ms),
                    forma.forma
                ),
            );
        } else if forma.ocorrencias >= 3 {
            registrar(
                "info",
                "repeticao",
                Some(forma.primeira_linha),
                format!(
                    "Forma repetida {} vezes — ainda não é N+1 clássico, mas vale vigiar se crescer: {}",
                    forma.ocorrencias, forma.forma
                ),
            );
        }
    }

    for (linha, tabela, linhas) in &explain.seq_scans {
        registrar(
            if *linhas >= 10_000 { "alta" } else { "media" },
            "seq-scan",
            Some(*linha),
            format!(
                "Seq Scan em {} ({} linhas estimadas): o banco lê a tabela inteira e filtra depois. Confira se um índice nas colunas do WHERE/Filter: muda o plano.",
                tabela,
                inteiro_pt(*linhas)
            ),
        );
    }
    for (linha, tabela, linhas) in &explain.full_scans {
        registrar(
            if *linhas >= 10_000 { "alta" } else { "media" },
            "full-scan",
            Some(*linha),
            format!(
                "Varredura completa (tipo ALL) em {} ({} linhas examinadas): nenhum índice foi usado. Confira as colunas do WHERE/JOIN dessa consulta.",
                tabela,
                inteiro_pt(*linhas)
            ),
        );
    }
    for linha in &explain.filesorts {
        registrar(
            "media",
            "filesort",
            Some(*linha),
            "Using filesort: o MySQL ordena o resultado à parte, sem índice que já entregue a ordem. Um índice terminando nas colunas do ORDER BY pode evitar a ordenação.".to_string(),
        );
    }
    for (linha, linhas) in &explain.sorts {
        registrar(
            if *linhas >= 10_000 { "alta" } else { "media" },
            "ordenacao-cara",
            Some(*linha),
            format!(
                "Nó Sort ordenando {} linhas: ordenação cara fora de índice. Se o ORDER BY é frequente, considere índice que termine nessas colunas (ou LIMIT menor).",
                inteiro_pt(*linhas)
            ),
        );
    }
    for linha in &explain.temporarios {
        registrar(
            "media",
            "temporario",
            Some(*linha),
            "Using temporary: tabela temporária para GROUP BY/DISTINCT — costuma andar junto de filesort e de falta de índice nas colunas agrupadas.".to_string(),
        );
    }

    // Achados por forma (uma vez por forma, não por ocorrência).
    let mut formas_vistas: Vec<String> = Vec::new();
    for consulta in &consultas {
        if let Some(ms) = consulta.duracao_ms {
            if ms >= 100.0 {
                registrar(
                    if ms >= 500.0 { "alta" } else { "media" },
                    "consulta-lenta",
                    Some(consulta.linha),
                    format!(
                        "Consulta lenta: {} na linha {} — {}",
                        ms_pt(ms),
                        consulta.linha,
                        forma_normalizada(&consulta.original)
                    ),
                );
            }
        }
        if formas_vistas.contains(&consulta.forma) {
            continue;
        }
        formas_vistas.push(consulta.forma.clone());
        let minuscula = consulta.original.to_lowercase();
        let colunas = colunas_da_consulta(&consulta.original);
        if minuscula.contains("select *") || minuscula.contains("select  *") {
            registrar(
                "info",
                "select-estrela",
                Some(consulta.linha),
                format!(
                    "SELECT * traz colunas que talvez ninguém leia e quebra com mudança de schema; liste as colunas: {}",
                    consulta.forma
                ),
            );
        }
        for (tabela, coluna) in &colunas.like_inicial {
            registrar(
                "media",
                "like-inicial",
                Some(consulta.linha),
                format!(
                    "LIKE começando por % em {}.{}: índice comum não resolve busca por trecho do meio — considere índice trigram/full-text ou repensar a busca.",
                    tabela, coluna
                ),
            );
        }
        for (funcao, tabela, coluna) in &colunas.funcoes {
            registrar(
                "media",
                "funcao-na-coluna",
                Some(consulta.linha),
                format!(
                    "{}({}.{}) no WHERE impede o uso de índice comum na coluna; normalize na escrita, guarde a forma canônica ou crie índice de expressão.",
                    funcao, tabela, coluna
                ),
            );
        }
        if let Some(offset) = numero_apos(&consulta.original, "offset ") {
            if offset >= 10_000 {
                registrar(
                    "media",
                    "offset-grande",
                    Some(consulta.linha),
                    format!(
                        "OFFSET {}: o banco lê e descarta {} linhas a cada página. Paginação por chave (WHERE id > último ORDER BY id LIMIT n) escala melhor.",
                        inteiro_pt(offset),
                        inteiro_pt(offset)
                    ),
                );
            }
        }
        let tem_where = minuscula.contains(" where ");
        if !tem_where && (consulta.comando == "DELETE" || consulta.comando == "UPDATE") {
            registrar(
                "alta",
                "sem-where",
                Some(consulta.linha),
                format!(
                    "{} sem WHERE atinge a tabela inteira: {}",
                    consulta.comando, consulta.forma
                ),
            );
        } else if !tem_where && consulta.comando == "SELECT" && !minuscula.contains(" limit ") {
            registrar(
                "media",
                "sem-where",
                Some(consulta.linha),
                format!(
                    "SELECT sem WHERE e sem LIMIT pode trazer a tabela inteira: {}",
                    consulta.forma
                ),
            );
        }
        if minuscula.contains(" order by ") && !minuscula.contains(" limit ") {
            registrar(
                "info",
                "ordenacao-sem-limite",
                Some(consulta.linha),
                format!(
                    "ORDER BY sem LIMIT ordena tudo o que o filtro trouxer; se a tela mostra só o topo, limite no banco: {}",
                    consulta.forma
                ),
            );
        }
    }

    if !explain.index_scans.is_empty() {
        let tabelas: Vec<String> = explain.index_scans.iter().map(|(_, t)| t.clone()).collect();
        registrar(
            "info",
            "index-scan",
            explain.index_scans.first().map(|(l, _)| *l),
            format!(
                "Index Scan observado em {} — parte do plano já usa índice; nem tudo é rocha dura.",
                tabelas.join(", ")
            ),
        );
    }
    if !consultas.is_empty() && explain.linhas == 0 {
        registrar(
            "info",
            "sem-explain",
            None,
            "Sem linhas de EXPLAIN no texto: os achados vêm só do formato das consultas. Cole também um EXPLAIN (ANALYZE) das consultas lentas para confirmar varreduras e ordenações.".to_string(),
        );
    }

    // Ordem: alta, média, info; dentro, pela linha. Profundidade ilustrativa.
    let posto = |s: &str| match s {
        "alta" => 0,
        "media" => 1,
        _ => 2,
    };
    achados.sort_by(|a, b| {
        posto(a.severidade)
            .cmp(&posto(b.severidade))
            .then(
                a.linha
                    .unwrap_or(usize::MAX)
                    .cmp(&b.linha.unwrap_or(usize::MAX)),
            )
            .then(a.tipo.cmp(b.tipo))
    });
    for (i, achado) in achados.iter_mut().enumerate() {
        let base = match achado.severidade {
            "alta" => 860,
            "media" => 560,
            _ => 280,
        };
        achado.profundidade_m = base + ((i % 4) as u32) * 35;
    }

    Sondagem {
        consultas,
        formas,
        achados,
        indices,
        linhas_explain: explain.linhas,
        seq_scans: explain.seq_scans.len(),
        full_scans: explain.full_scans.len(),
        index_scans: explain.index_scans.len(),
        filesorts: explain.filesorts.len(),
        sorts: explain.sorts.len(),
        temporarios: explain.temporarios.len(),
        linhas_examinadas_max: explain.linhas_examinadas_max,
    }
}

/// Relatório em texto (demo e `scan`), determinístico.
pub fn relatorio(sondagem: &Sondagem, cabecalho: &str) -> String {
    let mut s = String::new();
    s.push_str("ARA 438 — Sonda · A consulta, sondada até o fundo\n");
    s.push_str(&format!("{}\n\n", cabecalho));
    s.push_str(&format!(
        "{} consulta(s) · {} forma(s) distinta(s) · {} forma(s) em N+1 provável · {} linha(s) de EXPLAIN\n",
        sondagem.consultas.len(),
        sondagem.formas.len(),
        sondagem.formas_n_mais_um(),
        sondagem.linhas_explain
    ));
    s.push_str(&format!(
        "tempo somado {} ({} com duração no log) · mais lenta {} · profundidade máxima da amostra {} m\n",
        ms_pt(sondagem.duracao_total_ms()),
        sondagem.com_duracao(),
        ms_pt(sondagem.duracao_max_ms()),
        inteiro_pt(sondagem.profundidade_maxima_m() as u64)
    ));
    s.push_str(&format!(
        "planos: {} Seq Scan · {} varredura(s) ALL · {} Index Scan · {} filesort · {} Sort · {} temporária(s) · até {} linhas examinadas\n",
        sondagem.seq_scans,
        sondagem.full_scans,
        sondagem.index_scans,
        sondagem.filesorts,
        sondagem.sorts,
        sondagem.temporarios,
        inteiro_pt(sondagem.linhas_examinadas_max)
    ));
    s.push_str(&format!(
        "achados: {} alta · {} média · {} info · {} índice(s) sugerido(s)\n",
        sondagem.contar("alta"),
        sondagem.contar("media"),
        sondagem.contar("info"),
        sondagem.indices.len()
    ));

    if !sondagem.formas.is_empty() {
        s.push_str("\nFormas mais repetidas (testemunhos):\n");
        for forma in sondagem.formas.iter().take(8) {
            s.push_str(&format!(
                "  {:>3}×  {}  [somado {}]\n",
                forma.ocorrencias,
                forma.forma,
                ms_pt(forma.duracao_total_ms)
            ));
        }
    }
    if !sondagem.achados.is_empty() {
        s.push_str("\nAchados (do mais fundo ao mais raso):\n");
        for achado in &sondagem.achados {
            let onde = match achado.linha {
                Some(linha) => format!("linha {}", linha),
                None => "geral".to_string(),
            };
            s.push_str(&format!(
                "  [{} · {} · {} m] {}\n",
                achado.severidade, onde, achado.profundidade_m, achado.mensagem
            ));
        }
    }
    if !sondagem.indices.is_empty() {
        s.push_str("\nÍndices sugeridos (sugestão, não ordem — valide com EXPLAIN):\n");
        for indice in &sondagem.indices {
            s.push_str(&format!("  {}\n      {}\n", indice.ddl, indice.motivo));
        }
    }
    s.push_str(
        "\nHeurísticas sobre texto local: a Sonda nunca conecta em banco nem executa SQL.\n",
    );
    s
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn forma_agrupa_literais_e_numeros() {
        assert_eq!(
            forma_normalizada("SELECT * FROM itens WHERE pedido_id = 101;"),
            "select * from itens where pedido_id = ?"
        );
        assert_eq!(
            forma_normalizada("select * from itens where pedido_id = 202"),
            "select * from itens where pedido_id = ?"
        );
        assert_eq!(
            forma_normalizada(
                "SELECT nome FROM clientes WHERE email = 'a@b.c' AND id IN (1, 2, 3)"
            ),
            "select nome from clientes where email = ? and id in (?)"
        );
        assert_eq!(
            forma_normalizada("SELECT * FROM t WHERE a = $1 AND b = 'o''brien'"),
            "select * from t where a = ? and b = ?"
        );
    }

    #[test]
    fn n_mais_um_e_indice_de_fk() {
        let mut texto = String::new();
        for id in 1..=6 {
            texto.push_str(&format!(
                "duration: 2.0 ms statement: SELECT id FROM itens_pedido WHERE pedido_id = {};\n",
                id
            ));
        }
        let s = sondar(&texto);
        assert_eq!(s.consultas.len(), 6);
        assert_eq!(s.formas.len(), 1);
        assert_eq!(s.formas[0].ocorrencias, 6);
        assert_eq!(s.contar_tipo("n-mais-um"), 1);
        assert_eq!(s.indices.len(), 1);
        assert_eq!(
            s.indices[0].ddl,
            "CREATE INDEX idx_itens_pedido_pedido_id ON itens_pedido (pedido_id);"
        );
        assert_eq!(s.indices[0].suporte, 6);
    }

    #[test]
    fn explain_postgres_e_mysql() {
        let texto = "\
Seq Scan on pedidos  (cost=0.00..18420.33 rows=184203 width=96)\n\
  Filter: ((status)::text = 'pendente'::text)\n\
Index Scan using clientes_pkey on clientes  (cost=0.29..8.31 rows=1 width=40)\n\
| 1 | SIMPLE | relatorios | ALL | NULL | NULL | NULL | NULL | 98231 | Using filesort; Using temporary |\n";
        let s = sondar(texto);
        assert_eq!(s.seq_scans, 1);
        assert_eq!(s.full_scans, 1);
        assert_eq!(s.index_scans, 1);
        assert_eq!(s.filesorts, 1);
        assert_eq!(s.temporarios, 1);
        assert_eq!(s.linhas_examinadas_max, 184203);
        assert!(s.indices.iter().any(|i| i.ddl.contains("pedidos (status)")));
    }

    #[test]
    fn join_e_where_composto() {
        let s = sondar(
            "SELECT p.id, c.nome FROM pedidos p JOIN clientes c ON c.id = p.cliente_id \
             WHERE p.status = 'pago' AND p.criado_em >= '2026-01-01' ORDER BY p.criado_em DESC LIMIT 50;",
        );
        let ddls: Vec<&str> = s.indices.iter().map(|i| i.ddl.as_str()).collect();
        assert!(ddls.contains(
            &"CREATE INDEX idx_pedidos_status_criado_em ON pedidos (status, criado_em);"
        ));
        assert!(ddls.contains(&"CREATE INDEX idx_pedidos_cliente_id ON pedidos (cliente_id);"));
        // c.id é chave primária presumida: nenhum índice só de id.
        assert!(!ddls.iter().any(|d| d.contains("(id)")));
    }

    #[test]
    fn armadilhas_classicas() {
        let s = sondar(
            "SELECT id FROM produtos WHERE nome LIKE '%teclado%';\n\
             SELECT id FROM clientes WHERE lower(email) = 'a@b.c';\n\
             SELECT id FROM eventos ORDER BY criado_em DESC LIMIT 20 OFFSET 100000;\n\
             DELETE FROM sessoes;\n",
        );
        assert_eq!(s.contar_tipo("like-inicial"), 1);
        assert_eq!(s.contar_tipo("funcao-na-coluna"), 1);
        assert_eq!(s.contar_tipo("offset-grande"), 1);
        assert_eq!(s.contar_tipo("sem-where"), 1);
        // LIKE inicial não gera índice comum em produtos.nome.
        assert!(!s.indices.iter().any(|i| i.tabela == "produtos"));
        assert!(s
            .indices
            .iter()
            .any(|i| i.ddl.contains("clientes (lower(email))")));
    }

    #[test]
    fn duracoes_e_slow_log() {
        let s = sondar(
            "# Query_time: 1.500000  Lock_time: 0.000100 Rows_sent: 1\n\
             SELECT id FROM relatorios WHERE ano = 2025;\n\
             duration: 12,5 ms statement: SELECT id FROM clientes WHERE id = 7;\n",
        );
        assert_eq!(s.consultas.len(), 2);
        assert_eq!(s.consultas[0].duracao_ms, Some(1500.0));
        assert_eq!(s.consultas[1].duracao_ms, Some(12.5));
        assert_eq!(s.contar_tipo("consulta-lenta"), 1);
    }

    #[test]
    fn texto_vazio_e_multilinha() {
        let vazio = sondar("  \n# nada aqui\n");
        assert_eq!(vazio.consultas.len(), 0);
        assert_eq!(vazio.contar_tipo("sem-consultas"), 1);
        let s = sondar("SELECT id, nome\n  FROM clientes\n  WHERE cidade = 'Recife'\n  ORDER BY nome LIMIT 10;\n");
        assert_eq!(s.consultas.len(), 1);
        assert_eq!(s.consultas[0].tabelas, vec!["clientes".to_string()]);
        assert!(s.indices.iter().any(|i| i.ddl.contains("(cidade, nome)")));
    }

    #[test]
    fn formatacao_pt() {
        assert_eq!(inteiro_pt(184203), "184.203");
        assert_eq!(inteiro_pt(98231), "98.231");
        assert_eq!(inteiro_pt(42), "42");
        assert_eq!(ms_pt(842.5), "842,5 ms");
        assert_eq!(ms_pt(2248.5), "2.249 ms");
    }
}
