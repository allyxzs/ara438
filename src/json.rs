//! JSON mínimo (ler e escrever) só com a biblioteca padrão.
//! Suficiente para a API local: objetos, listas, textos com escapes
//! (inclusive `\uXXXX` com pares surrogados), números, bool e null.

#[derive(Debug, Clone, PartialEq)]
pub enum Valor {
    Nulo,
    Bool(bool),
    Numero(f64),
    Texto(String),
    Lista(Vec<Valor>),
    Objeto(Vec<(String, Valor)>),
}

impl Valor {
    pub fn texto(s: impl Into<String>) -> Valor {
        Valor::Texto(s.into())
    }
    pub fn inteiro(n: i64) -> Valor {
        Valor::Numero(n as f64)
    }
    pub fn objeto(campos: Vec<(&str, Valor)>) -> Valor {
        Valor::Objeto(
            campos
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        )
    }
    pub fn campo(&self, nome: &str) -> Option<&Valor> {
        match self {
            Valor::Objeto(campos) => campos.iter().find(|(k, _)| k == nome).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn como_texto(&self) -> Option<&str> {
        match self {
            Valor::Texto(s) => Some(s),
            _ => None,
        }
    }
    pub fn para_texto(&self) -> String {
        let mut s = String::new();
        self.escrever(&mut s);
        s
    }
    fn escrever(&self, s: &mut String) {
        match self {
            Valor::Nulo => s.push_str("null"),
            Valor::Bool(b) => s.push_str(if *b { "true" } else { "false" }),
            Valor::Numero(n) => {
                if n.fract() == 0.0 && n.abs() < 9.0e15 {
                    s.push_str(&format!("{}", *n as i64));
                } else {
                    // Uma casa basta para milissegundos; evita 2248.5000000000005.
                    let arredondado = (n * 10.0).round() / 10.0;
                    s.push_str(&format!("{}", arredondado));
                }
            }
            Valor::Texto(t) => escapar(t, s),
            Valor::Lista(itens) => {
                s.push('[');
                for (i, item) in itens.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    item.escrever(s);
                }
                s.push(']');
            }
            Valor::Objeto(campos) => {
                s.push('{');
                for (i, (k, v)) in campos.iter().enumerate() {
                    if i > 0 {
                        s.push(',');
                    }
                    escapar(k, s);
                    s.push(':');
                    v.escrever(s);
                }
                s.push('}');
            }
        }
    }
}

fn escapar(texto: &str, s: &mut String) {
    s.push('"');
    for c in texto.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
            c => s.push(c),
        }
    }
    s.push('"');
}

struct Leitor<'a> {
    chars: Vec<char>,
    pos: usize,
    _origem: &'a str,
}

impl<'a> Leitor<'a> {
    fn espacos(&mut self) {
        while self.pos < self.chars.len() && self.chars[self.pos].is_whitespace() {
            self.pos += 1;
        }
    }
    fn espiar(&mut self) -> Result<char, String> {
        self.espacos();
        self.chars
            .get(self.pos)
            .copied()
            .ok_or_else(|| "JSON truncado".to_string())
    }
    fn esperar(&mut self, esperado: char) -> Result<(), String> {
        if self.espiar()? == esperado {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("esperava '{}' na posição {}", esperado, self.pos))
        }
    }
    fn literal(&mut self, palavra: &str, valor: Valor) -> Result<Valor, String> {
        self.espacos();
        for esperado in palavra.chars() {
            if self.chars.get(self.pos) != Some(&esperado) {
                return Err(format!("literal inválido na posição {}", self.pos));
            }
            self.pos += 1;
        }
        Ok(valor)
    }
    fn texto(&mut self) -> Result<String, String> {
        self.esperar('"')?;
        let mut saida = String::new();
        loop {
            let c = *self
                .chars
                .get(self.pos)
                .ok_or_else(|| "texto JSON sem fechamento".to_string())?;
            self.pos += 1;
            match c {
                '"' => return Ok(saida),
                '\\' => {
                    let escape = *self
                        .chars
                        .get(self.pos)
                        .ok_or_else(|| "escape JSON truncado".to_string())?;
                    self.pos += 1;
                    match escape {
                        '"' => saida.push('"'),
                        '\\' => saida.push('\\'),
                        '/' => saida.push('/'),
                        'b' => saida.push('\u{0008}'),
                        'f' => saida.push('\u{000c}'),
                        'n' => saida.push('\n'),
                        'r' => saida.push('\r'),
                        't' => saida.push('\t'),
                        'u' => {
                            let codigo = self.hex4()?;
                            if (0xD800..0xDC00).contains(&codigo) {
                                // Par surrogado: espera \uDC00–\uDFFF.
                                if self.chars.get(self.pos) == Some(&'\\')
                                    && self.chars.get(self.pos + 1) == Some(&'u')
                                {
                                    self.pos += 2;
                                    let baixo = self.hex4()?;
                                    let combinado = 0x10000
                                        + ((codigo - 0xD800) << 10)
                                        + baixo.saturating_sub(0xDC00);
                                    saida.push(char::from_u32(combinado).unwrap_or('\u{fffd}'));
                                } else {
                                    saida.push('\u{fffd}');
                                }
                            } else {
                                saida.push(char::from_u32(codigo).unwrap_or('\u{fffd}'));
                            }
                        }
                        outro => return Err(format!("escape JSON inválido: \\{}", outro)),
                    }
                }
                c => saida.push(c),
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        let mut valor = 0u32;
        for _ in 0..4 {
            let c = *self
                .chars
                .get(self.pos)
                .ok_or_else(|| "\\u truncado".to_string())?;
            self.pos += 1;
            let digito = c
                .to_digit(16)
                .ok_or_else(|| format!("hexadecimal inválido: {}", c))?;
            valor = valor * 16 + digito;
        }
        Ok(valor)
    }
    fn numero(&mut self) -> Result<Valor, String> {
        self.espacos();
        let inicio = self.pos;
        while self.pos < self.chars.len()
            && matches!(
                self.chars[self.pos],
                '-' | '+' | '.' | 'e' | 'E' | '0'..='9'
            )
        {
            self.pos += 1;
        }
        let trecho: String = self.chars[inicio..self.pos].iter().collect();
        trecho
            .parse::<f64>()
            .map(Valor::Numero)
            .map_err(|_| format!("número JSON inválido: {}", trecho))
    }
    fn valor(&mut self, profundidade: usize) -> Result<Valor, String> {
        if profundidade > 100 {
            return Err("JSON aninhado demais".to_string());
        }
        match self.espiar()? {
            '{' => {
                self.pos += 1;
                let mut campos = Vec::new();
                if self.espiar()? == '}' {
                    self.pos += 1;
                    return Ok(Valor::Objeto(campos));
                }
                loop {
                    let chave = self.texto()?;
                    self.esperar(':')?;
                    let valor = self.valor(profundidade + 1)?;
                    campos.push((chave, valor));
                    match self.espiar()? {
                        ',' => self.pos += 1,
                        '}' => {
                            self.pos += 1;
                            return Ok(Valor::Objeto(campos));
                        }
                        outro => return Err(format!("esperava ',' ou '}}', achei '{}'", outro)),
                    }
                }
            }
            '[' => {
                self.pos += 1;
                let mut itens = Vec::new();
                if self.espiar()? == ']' {
                    self.pos += 1;
                    return Ok(Valor::Lista(itens));
                }
                loop {
                    itens.push(self.valor(profundidade + 1)?);
                    match self.espiar()? {
                        ',' => self.pos += 1,
                        ']' => {
                            self.pos += 1;
                            return Ok(Valor::Lista(itens));
                        }
                        outro => return Err(format!("esperava ',' ou ']', achei '{}'", outro)),
                    }
                }
            }
            '"' => Ok(Valor::Texto(self.texto()?)),
            't' => self.literal("true", Valor::Bool(true)),
            'f' => self.literal("false", Valor::Bool(false)),
            'n' => self.literal("null", Valor::Nulo),
            _ => self.numero(),
        }
    }
}

/// Analisa um documento JSON completo (sobra no fim é erro).
pub fn analisar(texto: &str) -> Result<Valor, String> {
    let mut leitor = Leitor {
        chars: texto.chars().collect(),
        pos: 0,
        _origem: texto,
    };
    let valor = leitor.valor(0)?;
    leitor.espacos();
    if leitor.pos != leitor.chars.len() {
        return Err(format!("sobra após o JSON na posição {}", leitor.pos));
    }
    Ok(valor)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ida_e_volta() {
        let documento = analisar(
            r#"{"texto":"SELECT 'ação'\nWHERE x = 1","n":12.5,"ok":true,"nada":null,"lista":[1,"dois"]}"#,
        )
        .unwrap();
        assert_eq!(
            documento.campo("texto").and_then(|v| v.como_texto()),
            Some("SELECT 'ação'\nWHERE x = 1")
        );
        let reescrito = documento.para_texto();
        assert_eq!(analisar(&reescrito).unwrap(), documento);
    }

    #[test]
    fn erros() {
        assert!(analisar("{").is_err());
        assert!(analisar("{} lixo").is_err());
        assert!(analisar(r#"{"a":}"#).is_err());
    }
}
