//! Núcleo de aplicação da suíte — o que a casca desktop comanda, **sem** Tauri e sem cofre do SO.
//!
//! - [`ne`]: as fontes cadastradas (mock e ao vivo), os DTOs e as funções `*_de` de cada operação.
//! - [`ao_vivo`]: cadastro da fonte real (telnet 23 CLI + telnet 1023 TL1), com segredo só no cofre.
//! - [`ams`]: fonte no servidor Nokia 5520 AMS (porta 9999): lista de OLTs e busca de ONT por OLT.
//! - [`busca`]: a busca da barra do topo (AMS, depois NE), o único campo de busca do app.
//! - [`guarda`]: trava de escrita (prévia → token de uso único → auditoria JSONL).
//!
//! A casca (`src-tauri`) só injeta `CofreDoSistema` e traduz `#[tauri::command]` → `*_de`.

pub mod ams;
pub mod ao_vivo;
pub mod busca;
pub mod guarda;
pub mod ne;
