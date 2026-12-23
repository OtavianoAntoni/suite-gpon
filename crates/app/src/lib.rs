//! Núcleo de aplicação da suíte — o que a casca desktop comanda, **sem** Tauri e sem cofre do SO.
//!
//! - [`ne`]: as fontes cadastradas (mock e ao vivo), os DTOs e as funções `*_de` de cada operação.
//! - [`ao_vivo`]: cadastro da fonte real (telnet 23 CLI + telnet 1023 TL1), com segredo só no cofre.
//! - [`guarda`]: trava de escrita (prévia → token de uso único → auditoria JSONL).
//!
//! A casca (`src-tauri`) só injeta `CofreDoSistema` e traduz `#[tauri::command]` → `*_de`.

pub mod ao_vivo;
pub mod guarda;
pub mod ne;
