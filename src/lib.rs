//! ARA 438 — Sonda.
//!
//! Sonda local de consultas SQL a partir de logs e saídas de `EXPLAIN`
//! já existentes em arquivo/texto: agrupa formas repetidas (N+1
//! provável), aponta varreduras completas (`Seq Scan` / tipo `ALL`),
//! ordenações caras (`filesort`, nó `Sort`, tabela temporária) e
//! sugere índices a partir de `WHERE`/`JOIN`/`ORDER BY`.
//!
//! Nunca conecta em banco de dados, nunca executa SQL, nenhuma crate
//! externa, nenhuma rede: o servidor web escuta apenas em
//! `127.0.0.1:4380` e só recebe o texto que a pessoa colar.

pub mod exemplo;
pub mod grafico;
pub mod json;
pub mod nucleo;
pub mod web;

/// Porta local da interface web.
pub const PORTA: u16 = 4380;
/// Endereço de escuta — sempre e somente o loopback.
pub const ENDERECO: &str = "127.0.0.1";
/// Nome do agente.
pub const NOME: &str = "ARA 438 — Sonda";
/// Slogan do agente.
pub const SLOGAN: &str = "A consulta, sondada até o fundo";
