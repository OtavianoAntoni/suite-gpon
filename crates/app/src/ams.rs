//! Fonte **AMS** (servidor Nokia 5520, porta 9999): cadastro, cofre, sessão e as três leituras.
//!
//! Canal separado da fonte ao vivo por telnet ([`crate::ao_vivo`]): aqui a resposta vem do
//! **inventário do AMS**, não do NE, e a tela mostra a origem.
//!
//! Regras que este módulo faz valer:
//! - **segredo só no cofre** (`cofre://nokia-ams/<id>/senha`); `fontes_ams.json` guarda host,
//!   porta, usuário e a impressão do certificado — nunca a senha;
//! - **autentica antes de gravar**; credencial recusada não grava nada e **não se repete** (o AMS
//!   bloqueia a conta). Senha salva que passe a ser recusada fica marcada e só um novo cadastro
//!   (mesmo id) a destrava;
//! - **uma sessão por AMS** por execução: abre no cadastro ou no start, é reusada, e depois de cair
//!   só volta por "reconectar";
//! - **R1:** busca de ONT só dentro de uma OLT escolhida (`neId`); não existe aqui leitura que
//!   liste as ONTs de um NE.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use ams_jmx::cliente::{self, Cliente, NeAms};
use ams_jmx::consulta::Achado;
use ams_jmx::Erro;
use gpon_cofre::{Cofre, Segredo};
use serde::{Deserialize, Serialize};

use crate::ao_vivo::normalizar_id;
use crate::ne::Aplicacao;

pub const PORTA_AMS: u16 = cliente::PORTA;
const ARQUIVO: &str = "fontes_ams.json";
const ORIGEM: &str = "AMS";

/// O que fica em disco — **sem segredo**.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ConfigAms {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    pub porta: u16,
    pub usuario: String,
    /// SHA-256 do certificado visto no cadastro; nas próximas conexões tem de ser o mesmo.
    #[serde(default)]
    pub certificado: Option<String>,
    /// O AMS recusou a senha guardada: não tentar de novo.
    #[serde(default)]
    pub recusada: bool,
}

impl ConfigAms {
    pub fn ref_senha(&self) -> String {
        format!("cofre://nokia-ams/{}/senha", self.id)
    }
}

/// Entrada da tela. Carrega a senha: **sem** `Debug`/`Serialize`, para não vazar em log.
#[derive(Deserialize)]
pub struct FonteAmsEntrada {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    #[serde(default)]
    pub porta: Option<u16>,
    pub usuario: String,
    pub senha: String,
    /// "Credenciais": regrava o acesso de uma fonte já cadastrada, mesmo conectada.
    #[serde(default)]
    pub regravar: bool,
}

impl FonteAmsEntrada {
    fn config(&self) -> Result<ConfigAms, String> {
        let texto = |v: &str, campo: &str| {
            let v = v.trim();
            if v.is_empty() {
                Err(format!("campo obrigatório vazio: {campo}"))
            } else {
                Ok(v.to_string())
            }
        };
        if self.senha.is_empty() {
            return Err("campo obrigatório vazio: senha".into());
        }
        let porta = self.porta.unwrap_or(PORTA_AMS);
        if porta == 0 {
            return Err("porta inválida".into());
        }
        Ok(ConfigAms {
            id: normalizar_id(&self.id)?,
            rotulo: texto(&self.rotulo, "rótulo")?,
            host: texto(&self.host, "host")?,
            porta,
            usuario: texto(&self.usuario, "usuário")?,
            certificado: None,
            recusada: false,
        })
    }
}

/// O que o núcleo precisa de uma sessão AMS (os testes usam uma de mentira).
pub trait SessaoAms: Send {
    fn listar_nes(&mut self) -> Result<Vec<NeAms>, Erro>;
    fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Result<Vec<Achado>, Erro>;
    fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Result<Vec<Achado>, Erro>;
    fn detalhar_ont(&mut self, moid: &str) -> Result<Vec<Achado>, Erro>;
    /// `false` = a conexão caiu; a sessão tem de ser descartada.
    fn viva(&self) -> bool;
    fn certificado(&self) -> String;
}

impl SessaoAms for Cliente {
    fn listar_nes(&mut self) -> Result<Vec<NeAms>, Erro> {
        Cliente::listar_nes(self)
    }
    fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::buscar_serial(self, ne_id, serial)
    }
    fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::buscar_alias(self, ne_id, trecho)
    }
    fn detalhar_ont(&mut self, moid: &str) -> Result<Vec<Achado>, Erro> {
        Cliente::detalhar_ont(self, moid)
    }
    fn viva(&self) -> bool {
        Cliente::viva(self)
    }
    fn certificado(&self) -> String {
        Cliente::certificado(self).to_string()
    }
}

/// Abre uma sessão: `(config, senha)` → sessão autenticada.
pub type Conector =
    Box<dyn Fn(&ConfigAms, &str) -> Result<Box<dyn SessaoAms>, Erro> + Send + Sync>;

fn conector_real() -> Conector {
    Box::new(|cfg, senha| {
        let c = Cliente::conectar(
            &cfg.host,
            cfg.porta,
            &cfg.usuario,
            senha,
            cfg.certificado.as_deref(),
        )?;
        Ok(Box::new(c) as Box<dyn SessaoAms>)
    })
}

struct Situacao {
    cfg: ConfigAms,
    conectada: bool,
    motivo: Option<String>,
}

#[derive(Default)]
struct Conexao {
    sessao: Option<Box<dyn SessaoAms>>,
    /// Lista de OLTs da sessão atual (uma leitura por sessão).
    nes: Option<Vec<NeAms>>,
}

struct FonteAms {
    /// Trava curta: a tela lê o estado sem esperar uma chamada de rede em curso.
    situacao: RwLock<Situacao>,
    /// Uma chamada por vez na sessão.
    conexao: Mutex<Conexao>,
}

impl FonteAms {
    fn nova(cfg: ConfigAms, conexao: Conexao) -> Self {
        let conectada = conexao.sessao.is_some();
        FonteAms {
            situacao: RwLock::new(Situacao {
                cfg,
                conectada,
                motivo: None,
            }),
            conexao: Mutex::new(conexao),
        }
    }

    fn cfg(&self) -> ConfigAms {
        ler(&self.situacao).cfg.clone()
    }

    fn marcar(&self, conectada: bool, motivo: Option<String>) {
        let mut s = escrever(&self.situacao);
        s.conectada = conectada;
        s.motivo = motivo;
    }

    fn conexao(&self) -> MutexGuard<'_, Conexao> {
        self.conexao.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn dto(&self) -> FonteAmsDto {
        let s = ler(&self.situacao);
        FonteAmsDto {
            id: s.cfg.id.clone(),
            rotulo: s.cfg.rotulo.clone(),
            host: s.cfg.host.clone(),
            porta: s.cfg.porta,
            usuario: s.cfg.usuario.clone(),
            conectada: s.conectada,
            motivo: s.motivo.clone(),
        }
    }
}

fn ler<T>(t: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    t.read().unwrap_or_else(|e| e.into_inner())
}

fn escrever<T>(t: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    t.write().unwrap_or_else(|e| e.into_inner())
}

/// As fontes AMS do app.
pub struct FontesAms {
    fontes: RwLock<Vec<Arc<FonteAms>>>,
    /// Um cadastro por vez: dois juntos abririam duas sessões no mesmo AMS.
    cadastro: Mutex<()>,
    conector: Conector,
}

impl Default for FontesAms {
    fn default() -> Self {
        Self::com_conector(conector_real())
    }
}

impl FontesAms {
    pub fn com_conector(conector: Conector) -> Self {
        FontesAms {
            fontes: RwLock::new(Vec::new()),
            cadastro: Mutex::new(()),
            conector,
        }
    }

    fn todas(&self) -> Vec<Arc<FonteAms>> {
        ler(&self.fontes).clone()
    }

    fn achar(&self, id: &str) -> Result<Arc<FonteAms>, String> {
        self.todas()
            .into_iter()
            .find(|f| ler(&f.situacao).cfg.id == id)
            .ok_or_else(|| format!("fonte AMS desconhecida: {id}"))
    }

    fn configs(&self) -> Vec<ConfigAms> {
        self.todas().iter().map(|f| f.cfg()).collect()
    }

    /// Abre a sessão de uma fonte já cadastrada, com a senha do cofre. **Uma** tentativa.
    fn abrir(&self, f: &FonteAms, conexao: &mut Conexao, cofre: &dyn Cofre) -> Result<(), String> {
        let cfg = f.cfg();
        let tentativa = if cfg.recusada {
            Err("o AMS já recusou a senha guardada; informe a senha certa em \"Credenciais\" \
                 (repetir bloqueia a conta)"
                .to_string())
        } else {
            match cofre.ler(&cfg.ref_senha()) {
                Err(e) => Err(e.to_string()),
                Ok(senha) => (self.conector)(&cfg, senha.expor()).map_err(|e| {
                    if matches!(e, Erro::Recusado(_)) {
                        escrever(&f.situacao).cfg.recusada = true;
                    }
                    mensagem_de_conexao(&cfg, &e)
                }),
            }
        };
        match tentativa {
            Ok(sessao) => {
                escrever(&f.situacao)
                    .cfg
                    .certificado
                    .get_or_insert_with(|| sessao.certificado());
                conexao.sessao = Some(sessao);
                f.marcar(true, None);
                Ok(())
            }
            Err(motivo) => {
                f.marcar(false, Some(motivo.clone()));
                Err(motivo)
            }
        }
    }

    /// Roda uma leitura na sessão aberta. Sessão que caiu é descartada e **não** reabre sozinha.
    fn na_sessao<T>(
        &self,
        f: &FonteAms,
        conexao: &mut Conexao,
        cofre: &dyn Cofre,
        leitura: impl FnOnce(&mut dyn SessaoAms) -> Result<T, Erro>,
    ) -> Result<T, String> {
        if conexao.sessao.is_none() {
            if let Some(motivo) = ler(&f.situacao).motivo.clone() {
                return Err(format!("AMS sem sessão — use \"reconectar\". Motivo: {motivo}"));
            }
            self.abrir(f, conexao, cofre)?;
        }
        let Some(sessao) = conexao.sessao.as_mut() else {
            return Err("AMS sem sessão — use \"reconectar\"".into());
        };
        match leitura(sessao.as_mut()) {
            Ok(v) => Ok(v),
            Err(e) if sessao.viva() => Err(e.to_string()),
            Err(e) => {
                let motivo = format!("a sessão com o AMS caiu ou expirou ({e})");
                conexao.sessao = None;
                conexao.nes = None;
                f.marcar(false, Some(motivo.clone()));
                Err(format!("{motivo} — use \"reconectar\""))
            }
        }
    }

    fn nes(
        &self,
        f: &FonteAms,
        conexao: &mut Conexao,
        cofre: &dyn Cofre,
    ) -> Result<Vec<NeAms>, String> {
        if let (Some(nes), true) = (&conexao.nes, conexao.sessao.is_some()) {
            return Ok(nes.clone());
        }
        let nes = self.na_sessao(f, conexao, cofre, |s| s.listar_nes())?;
        conexao.nes = Some(nes.clone());
        Ok(nes)
    }

    /// Fecha as sessões (saída do app). Fonte no meio de uma chamada é deixada para o SO fechar,
    /// para a saída não travar.
    pub fn encerrar(&self) {
        for f in self.todas() {
            if let Ok(mut c) = f.conexao.try_lock() {
                c.sessao = None;
                c.nes = None;
                f.marcar(false, None);
            }
        }
    }
}

fn mensagem_de_conexao(cfg: &ConfigAms, e: &Erro) -> String {
    let alvo = format!("{}:{}", cfg.host, cfg.porta);
    match e {
        Erro::Recusado(_) => format!(
            "o AMS {alvo} recusou usuário/senha. Não repita sem conferir a senha: a conta pode ser \
             bloqueada"
        ),
        Erro::Tls(m) if m.starts_with("certificado diferente") => format!(
            "o certificado do AMS {alvo} mudou desde o cadastro ({m}). A senha não foi enviada. Se \
             a troca é esperada, regrave a senha em \"Credenciais\" (com a sessão aberta, \
             \"reconectar\" antes)"
        ),
        outro => format!("não conectei no AMS {alvo}: {outro}"),
    }
}

pub fn ler_arquivo(caminho: &Path) -> Result<Vec<ConfigAms>, String> {
    match std::fs::read_to_string(caminho) {
        Ok(txt) => serde_json::from_str(&txt)
            .map_err(|e| format!("{}: JSON inválido: {e}", caminho.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("não consegui ler {}: {e}", caminho.display())),
    }
}

fn gravar_arquivo(caminho: &Path, cfgs: &[ConfigAms]) -> Result<(), String> {
    if let Some(pai) = caminho.parent() {
        std::fs::create_dir_all(pai).map_err(|e| format!("criar {}: {e}", pai.display()))?;
    }
    let json = serde_json::to_string_pretty(cfgs).map_err(|e| e.to_string())?;
    std::fs::write(caminho, json).map_err(|e| format!("gravar {}: {e}", caminho.display()))
}

// ---------- DTOs ----------

#[derive(Serialize, Debug, Clone)]
pub struct FonteAmsDto {
    pub id: String,
    pub rotulo: String,
    pub host: String,
    pub porta: u16,
    pub usuario: String,
    pub conectada: bool,
    pub motivo: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OltAmsDto {
    pub origem: &'static str,
    pub ne_id: i64,
    pub nome: String,
    /// PAP (agrupamento do AMS); só o número é conhecido.
    pub regiao: String,
}

#[derive(Serialize, Debug, Clone, PartialEq, Eq)]
pub struct OntAmsDto {
    pub origem: &'static str,
    pub ne_id: Option<i64>,
    /// `friendlyName` do AMS, como veio.
    pub nome_amigavel: Option<String>,
    /// `LT4 · PON 1 · ONT 122 (1/1/4/1/122)`, tirado do `friendlyName`.
    pub caminho: Option<String>,
    pub moid: Option<String>,
    pub serial: Option<String>,
    pub alias1: Option<String>,
    pub alias2: Option<String>,
    pub loc_id: Option<String>,
    /// Atributos que não são os quatro acima.
    pub outros: Vec<(String, String)>,
}

#[derive(Serialize, Debug)]
pub struct BuscaAmsDto {
    pub origem: &'static str,
    pub ne_id: i64,
    pub olt: String,
    pub criterio: String,
    pub valor: String,
    pub itens: Vec<OntAmsDto>,
    /// Bateu no teto de resultados: pode haver mais.
    pub no_teto: bool,
}

/// `…:R1.S1.LT4.PON1.ONT122` → `LT4 · PON 1 · ONT 122 (1/1/4/1/122)`. O caminho **não** sai do
/// `moid`: `slotNr` não é o número da LT.
pub fn caminho_legivel(nome_amigavel: &str) -> Option<String> {
    let caminho = nome_amigavel.rsplit(':').next()?;
    let mut partes = caminho.split('.');
    let mut numero = |prefixo: &str| -> Option<u32> {
        partes.next()?.strip_prefix(prefixo)?.parse().ok()
    };
    let (rack, subrack) = (numero("R")?, numero("S")?);
    let (lt, pon, ont) = (numero("LT")?, numero("PON")?, numero("ONT")?);
    partes.next().is_none().then(|| {
        format!("LT{lt} · PON {pon} · ONT {ont} ({rack}/{subrack}/{lt}/{pon}/{ont})")
    })
}

fn ont_dto(a: &Achado) -> OntAmsDto {
    let valor = |nome: &str| {
        a.atributos
            .iter()
            .find(|(n, _)| n == nome)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty() && v != "null")
    };
    OntAmsDto {
        origem: ORIGEM,
        ne_id: a.ne_id.as_deref().and_then(|n| n.parse().ok()),
        nome_amigavel: a.nome_amigavel.clone(),
        caminho: a.nome_amigavel.as_deref().and_then(caminho_legivel),
        moid: a.moid.as_ref().map(|m| m.texto.clone()),
        serial: valor(cliente::ATRIBUTO_SERIAL),
        alias1: valor(cliente::ATRIBUTO_ALIAS1),
        alias2: valor(cliente::ATRIBUTO_ALIAS2),
        loc_id: valor(cliente::ATRIBUTO_LOC_ID),
        outros: a
            .atributos
            .iter()
            .filter(|(n, _)| !cliente::ATRIBUTOS_ONT.contains(&n.as_str()))
            .cloned()
            .collect(),
    }
}

// ---------- operações do app ----------

impl Aplicacao {
    fn caminho_ams(&self) -> Option<PathBuf> {
        self.caminho_em_dados(ARQUIVO)
    }

    fn guardar_ams(&self) {
        let Some(caminho) = self.caminho_ams() else {
            return;
        };
        if let Err(e) = gravar_arquivo(&caminho, &self.ams.configs()) {
            self.avisar(format!("cadastro das fontes AMS não gravado em disco: {e}"));
        }
    }

    /// Start: relê `fontes_ams.json` e tenta abrir cada sessão uma vez.
    pub fn carregar_fontes_ams(&self) {
        let Some(caminho) = self.caminho_ams() else {
            return;
        };
        let cfgs = match ler_arquivo(&caminho) {
            Ok(c) => c,
            Err(e) => {
                self.avisar(format!("fontes AMS não carregadas: {e}"));
                return;
            }
        };
        if cfgs.is_empty() {
            return;
        }
        for cfg in cfgs {
            let id = cfg.id.clone();
            let fonte = Arc::new(FonteAms::nova(cfg, Conexao::default()));
            escrever(&self.ams.fontes).push(Arc::clone(&fonte));
            let aberta = self
                .ams
                .abrir(&fonte, &mut fonte.conexao(), self.cofre.as_ref());
            if let Err(motivo) = aberta {
                self.avisar(format!("fonte AMS '{id}' sem sessão: {motivo}"));
            }
        }
        // A marca de senha recusada e a impressão do certificado podem ter mudado.
        self.guardar_ams();
    }

    pub fn fontes_ams_de(&self) -> Vec<FonteAmsDto> {
        self.ams.todas().iter().map(|f| f.dto()).collect()
    }

    /// Cadastra, refaz o cadastro de uma fonte sem sessão ou, com `regravar`, troca a credencial
    /// de uma conectada no mesmo endereço: autentica **antes** de gravar e de soltar a sessão atual.
    pub fn adicionar_fonte_ams(&self, entrada: FonteAmsEntrada) -> Result<FonteAmsDto, String> {
        let cfg = entrada.config()?;
        let _um_por_vez = self.ams.cadastro.lock().unwrap_or_else(|e| e.into_inner());
        let mut anterior = None;
        // Regravar com a sessão aberta mantém o certificado fixado.
        let mut fixado = None;
        for (i, f) in self.ams.todas().iter().enumerate() {
            let s = ler(&f.situacao);
            let mesmo_endereco =
                s.cfg.porta == cfg.porta && s.cfg.host.eq_ignore_ascii_case(&cfg.host);
            if s.cfg.id == cfg.id {
                if s.conectada {
                    if !(entrada.regravar && mesmo_endereco) {
                        return Err(format!("já existe fonte AMS '{}' conectada", cfg.id));
                    }
                    fixado = s.cfg.certificado.clone();
                }
                anterior = Some(i);
            } else if mesmo_endereco {
                return Err(format!(
                    "este AMS já está cadastrado como '{}' (uma sessão por AMS)",
                    s.cfg.id
                ));
            }
        }
        let cfg = ConfigAms {
            certificado: fixado,
            ..cfg
        };

        let sessao = (self.ams.conector)(&cfg, &entrada.senha)
            .map_err(|e| format!("{}. Nada foi gravado", mensagem_de_conexao(&cfg, &e)))?;
        // Se o cofre recusar, a sessão cai aqui (e avisa o AMS).
        self.cofre
            .guardar(&cfg.ref_senha(), &Segredo::novo(entrada.senha))
            .map_err(|e| format!("cofre recusou a senha do AMS: {e}"))?;

        let cfg = ConfigAms {
            certificado: Some(sessao.certificado()),
            ..cfg
        };
        let fonte = Arc::new(FonteAms::nova(
            cfg,
            Conexao {
                sessao: Some(sessao),
                nes: None,
            },
        ));
        let dto = fonte.dto();
        // A sessão substituída só é solta no fim, fora da trava da lista (a tela não espera).
        let _substituida = {
            let mut lista = escrever(&self.ams.fontes);
            match anterior {
                Some(i) => Some(std::mem::replace(&mut lista[i], fonte)),
                None => {
                    lista.push(fonte);
                    None
                }
            }
        };
        self.guardar_ams();
        Ok(dto)
    }

    /// Fecha a sessão atual (se houver) e abre outra. É o operador que manda, não um laço.
    pub fn reconectar_fonte_ams(&self, id: &str) -> Result<FonteAmsDto, String> {
        let fonte = self.ams.achar(id)?;
        let aberta = {
            let mut conexao = fonte.conexao();
            *conexao = Conexao::default();
            fonte.marcar(false, None);
            self.ams.abrir(&fonte, &mut conexao, self.cofre.as_ref())
        };
        self.guardar_ams();
        aberta.map(|()| fonte.dto())
    }

    /// Todos os NEs que o AMS conhece.
    pub fn olts_ams_de(&self, fonte: &str) -> Result<Vec<OltAmsDto>, String> {
        let f = self.ams.achar(fonte)?;
        let nes = self.ams.nes(&f, &mut f.conexao(), self.cofre.as_ref())?;
        Ok(nes
            .into_iter()
            .map(|n| OltAmsDto {
                origem: ORIGEM,
                ne_id: n.ne_id,
                nome: n.nome,
                regiao: format!("PAP {}", n.pap),
            })
            .collect())
    }

    /// Busca de ONT **dentro de uma OLT**, por `serial` (exato) ou `alias` (trecho).
    pub fn buscar_ont_ams(
        &self,
        fonte: &str,
        ne_id: Option<i64>,
        criterio: &str,
        valor: &str,
    ) -> Result<BuscaAmsDto, String> {
        let Some(ne_id) = ne_id else {
            return Err("escolha uma OLT antes de buscar: a busca no AMS é sempre dentro de uma \
                        OLT"
                .into());
        };
        // Entrada ruim é recusada antes de gastar sessão.
        let (por_serial, valor) = match criterio {
            "serial" => (true, cliente::normalizar_serial(valor)),
            "alias" => (false, cliente::normalizar_alias(valor)),
            outro => return Err(format!("critério desconhecido: {outro} (use serial ou alias)")),
        };
        let valor = valor.map_err(|e| e.to_string())?;

        let f = self.ams.achar(fonte)?;
        let cofre = self.cofre.as_ref();
        let mut conexao = f.conexao();
        let olt = self
            .ams
            .nes(&f, &mut conexao, cofre)?
            .into_iter()
            .find(|n| n.ne_id == ne_id)
            .ok_or_else(|| format!("a OLT neId {ne_id} não está na lista deste AMS"))?;
        let achados = self.ams.na_sessao(&f, &mut conexao, cofre, |s| {
            if por_serial {
                s.buscar_serial(ne_id, &valor)
            } else {
                s.buscar_alias(ne_id, &valor)
            }
        })?;
        Ok(BuscaAmsDto {
            origem: ORIGEM,
            ne_id,
            olt: olt.nome,
            criterio: criterio.to_string(),
            valor,
            no_teto: achados.len() >= cliente::MAX_ACHADOS as usize,
            itens: achados.iter().map(ont_dto).collect(),
        })
    }

    /// Uma ONT pelo `moid` que a busca devolveu.
    pub fn detalhe_ont_ams(&self, fonte: &str, moid: &str) -> Result<OntAmsDto, String> {
        let f = self.ams.achar(fonte)?;
        let achados =
            self.ams
                .na_sessao(&f, &mut f.conexao(), self.cofre.as_ref(), |s| {
                    s.detalhar_ont(moid)
                })?;
        achados.first().map(ont_dto).ok_or_else(|| {
            "o AMS não devolveu a ONT (ou a resposta veio num formato ainda não mapeado)".into()
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use gpon_cofre::CofreEmMemoria;

    /// O que o AMS de mentira faz e o que registrou.
    #[derive(Default)]
    struct Roteiro {
        chamadas: Vec<String>,
        /// Certificado fixado que cada login recebeu.
        certificados: Vec<Option<String>>,
        recusar: bool,
        /// A próxima leitura falha derrubando a conexão.
        derrubar: bool,
    }

    struct Falsa {
        roteiro: Arc<Mutex<Roteiro>>,
        viva: bool,
    }

    impl Falsa {
        fn registrar(&mut self, o_que: String) -> Result<(), Erro> {
            let mut r = self.roteiro.lock().unwrap();
            r.chamadas.push(o_que);
            if r.derrubar {
                r.derrubar = false;
                self.viva = false;
                return Err(Erro::Io(std::io::ErrorKind::ConnectionReset.into()));
            }
            Ok(())
        }
    }

    impl Drop for Falsa {
        fn drop(&mut self) {
            self.roteiro.lock().unwrap().chamadas.push("fechou".into());
        }
    }

    fn achado() -> Achado {
        Achado {
            moid: None,
            nome_amigavel: Some("OLT-TESTE:R1.S1.LT4.PON1.ONT7".into()),
            ne_id: Some("9".into()),
            atributos: vec![
                (cliente::ATRIBUTO_SERIAL.into(), "TESTE0000001".into()),
                (cliente::ATRIBUTO_ALIAS1.into(), "cliente teste".into()),
                (cliente::ATRIBUTO_ALIAS2.into(), "null".into()),
                ("outroAtributo".into(), "x".into()),
            ],
        }
    }

    impl SessaoAms for Falsa {
        fn listar_nes(&mut self) -> Result<Vec<NeAms>, Erro> {
            self.registrar("nes".into())?;
            Ok(vec![NeAms {
                ne_id: 9,
                nome: "OLT-TESTE".into(),
                pap: 3,
            }])
        }
        fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("serial {ne_id} {serial}"))?;
            Ok(vec![achado()])
        }
        fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("alias {ne_id} {trecho}"))?;
            Ok(Vec::new())
        }
        fn detalhar_ont(&mut self, moid: &str) -> Result<Vec<Achado>, Erro> {
            self.registrar(format!("detalhe {moid}"))?;
            Ok(Vec::new())
        }
        fn viva(&self) -> bool {
            self.viva
        }
        fn certificado(&self) -> String {
            "ab12".into()
        }
    }

    /// Pasta temporária própria de cada teste, apagada no fim.
    struct Pasta(PathBuf);

    impl Pasta {
        fn nova(nome: &str) -> Self {
            let p = std::env::temp_dir().join(format!("gpon-ams-{nome}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            Pasta(p)
        }
    }

    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    type Compartilhado = Arc<Mutex<Roteiro>>;

    /// App com cofre em memória (já com `senhas`) e o AMS de mentira.
    fn app(pasta: &Pasta, senhas: &[(&str, &str)]) -> (Aplicacao, Compartilhado) {
        let roteiro: Compartilhado = Arc::default();
        let cofre = CofreEmMemoria::novo();
        for (referencia, senha) in senhas {
            cofre.guardar(referencia, &Segredo::novo(*senha)).unwrap();
        }
        let mut app = Aplicacao::carregar(Box::new(cofre));
        let do_conector = Arc::clone(&roteiro);
        app.ams = FontesAms::com_conector(Box::new(move |cfg, _senha| {
            let mut r = do_conector.lock().unwrap();
            r.chamadas.push(format!("login {}", cfg.id));
            r.certificados.push(cfg.certificado.clone());
            if r.recusar {
                return Err(Erro::Recusado("não".into()));
            }
            Ok(Box::new(Falsa {
                roteiro: Arc::clone(&do_conector),
                viva: true,
            }) as Box<dyn SessaoAms>)
        }));
        app.definir_dir_dados(pasta.0.clone());
        (app, roteiro)
    }

    fn entrada(id: &str, host: &str) -> FonteAmsEntrada {
        FonteAmsEntrada {
            id: id.into(),
            rotulo: "AMS lab".into(),
            host: host.into(),
            porta: None,
            usuario: "analista".into(),
            senha: "senha-secreta".into(),
            regravar: false,
        }
    }

    /// O que o popup "Credenciais" manda para a fonte `ams-1`.
    fn regravacao(host: &str, senha: &str) -> FonteAmsEntrada {
        FonteAmsEntrada {
            senha: senha.into(),
            regravar: true,
            ..entrada("ams-1", host)
        }
    }

    fn senha_no_cofre(app: &Aplicacao) -> String {
        let segredo = app.cofre.ler("cofre://nokia-ams/ams-1/senha").unwrap();
        segredo.expor().to_string()
    }

    fn chamadas(r: &Compartilhado) -> Vec<String> {
        r.lock().unwrap().chamadas.clone()
    }

    fn arquivo(pasta: &Pasta) -> Option<String> {
        std::fs::read_to_string(pasta.0.join(ARQUIVO)).ok()
    }

    #[test]
    fn cadastro_autentica_e_grava_a_senha_so_no_cofre() {
        let pasta = Pasta::nova("cadastro");
        let (app, r) = app(&pasta, &[]);
        let dto = app.adicionar_fonte_ams(entrada(" AMS-1 ", "ams.lab")).unwrap();
        assert_eq!((dto.id.as_str(), dto.porta, dto.conectada), ("ams-1", 9999, true));
        assert_eq!(
            app.cofre.ler("cofre://nokia-ams/ams-1/senha").unwrap().expor(),
            "senha-secreta"
        );
        let disco = arquivo(&pasta).unwrap();
        assert!(!disco.contains("secreta"), "senha no arquivo: {disco}");
        assert!(disco.contains("ab12"), "certificado fixado: {disco}");
        assert_eq!(chamadas(&r), ["login ams-1"]);
    }

    #[test]
    fn credencial_recusada_nao_grava_nada_e_tenta_uma_vez() {
        let pasta = Pasta::nova("recusa");
        let (app, r) = app(&pasta, &[]);
        r.lock().unwrap().recusar = true;
        let e = app.adicionar_fonte_ams(entrada("ams-1", "ams.lab")).unwrap_err();
        assert!(e.contains("recusou") && e.contains("Nada foi gravado"), "{e}");
        assert!(app.cofre.ler("cofre://nokia-ams/ams-1/senha").is_err());
        assert!(arquivo(&pasta).is_none());
        assert!(app.fontes_ams_de().is_empty());
        assert_eq!(chamadas(&r), ["login ams-1"]);
    }

    #[test]
    fn uma_sessao_por_ams_e_a_lista_de_olts_e_lida_uma_vez() {
        let pasta = Pasta::nova("sessao");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        let e = app.adicionar_fonte_ams(entrada("b", "AMS.LAB")).unwrap_err();
        assert!(e.contains("uma sessão por AMS"), "{e}");
        assert!(app.adicionar_fonte_ams(entrada("a", "ams.lab")).is_err());

        let olts = app.olts_ams_de("a").unwrap();
        assert_eq!((olts[0].ne_id, olts[0].regiao.as_str(), olts[0].origem), (9, "PAP 3", "AMS"));
        app.olts_ams_de("a").unwrap();
        assert_eq!(chamadas(&r), ["login a", "nes"]);
    }

    #[test]
    fn busca_exige_olt_e_entrada_boa_antes_de_tocar_no_ams() {
        let pasta = Pasta::nova("busca");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();

        let e = app.buscar_ont_ams("a", None, "serial", "TESTE0000001").unwrap_err();
        assert!(e.contains("escolha uma OLT"), "{e}");
        assert!(app.buscar_ont_ams("a", Some(9), "alias", "%%%").is_err());
        assert!(app.buscar_ont_ams("a", Some(9), "serial", "x").is_err());
        assert!(app.buscar_ont_ams("a", Some(9), "nome", "abc").is_err());
        assert_eq!(chamadas(&r), ["login a"]);

        let e = app.buscar_ont_ams("a", Some(1), "serial", "TESTE0000001").unwrap_err();
        assert!(e.contains("não está na lista"), "{e}");

        let b = app.buscar_ont_ams("a", Some(9), "serial", "teste:0000001").unwrap();
        assert_eq!((b.olt.as_str(), b.valor.as_str(), b.no_teto), ("OLT-TESTE", "TESTE0000001", false));
        let ont = &b.itens[0];
        assert_eq!(ont.caminho.as_deref(), Some("LT4 · PON 1 · ONT 7 (1/1/4/1/7)"));
        assert_eq!(ont.alias1.as_deref(), Some("cliente teste"));
        assert_eq!(ont.alias2, None);
        assert_eq!(ont.outros, [("outroAtributo".to_string(), "x".to_string())]);
        assert!(app.buscar_ont_ams("a", Some(9), "alias", "cliente").unwrap().itens.is_empty());
        assert_eq!(
            chamadas(&r),
            ["login a", "nes", "serial 9 TESTE0000001", "alias 9 cliente"]
        );
        assert!(app.detalhe_ont_ams("a", "/elementNr=1/ontNr=1").unwrap_err().contains("não devolveu"));
    }

    #[test]
    fn sessao_que_cai_so_volta_por_reconectar() {
        let pasta = Pasta::nova("queda");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        r.lock().unwrap().derrubar = true;
        let e = app.olts_ams_de("a").unwrap_err();
        assert!(e.contains("caiu ou expirou") && e.contains("reconectar"), "{e}");
        let e = app.olts_ams_de("a").unwrap_err();
        assert!(e.contains("sem sessão"), "{e}");
        assert!(!app.fontes_ams_de()[0].conectada);
        assert_eq!(chamadas(&r), ["login a", "nes", "fechou"]);

        assert!(app.reconectar_fonte_ams("a").unwrap().conectada);
        app.olts_ams_de("a").unwrap();
        // Reconectar fecha a anterior antes de abrir a nova; sair do app fecha a atual.
        app.reconectar_fonte_ams("a").unwrap();
        app.ams.encerrar();
        assert_eq!(
            chamadas(&r)[3..],
            ["login a", "nes", "fechou", "login a", "fechou"]
        );
    }

    #[test]
    fn start_reconecta_e_senha_recusada_nao_se_repete() {
        let pasta = Pasta::nova("start");
        let senhas = [("cofre://nokia-ams/a/senha", "velha")];
        {
            let (app, _) = app(&pasta, &[]);
            app.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap();
        }
        // Sem cadastro, o start não cria arquivo.
        let vazia = Pasta::nova("start-vazio");
        app(&vazia, &[]).0.carregar_fontes_ams();
        assert!(arquivo(&vazia).is_none());

        let (app1, r) = app(&pasta, &senhas);
        app1.carregar_fontes_ams();
        assert!(app1.fontes_ams_de()[0].conectada);
        assert_eq!(chamadas(&r), ["login a"]);
        drop(app1);

        let (app2, r) = app(&pasta, &senhas);
        r.lock().unwrap().recusar = true;
        app2.carregar_fontes_ams();
        assert!(!app2.fontes_ams_de()[0].conectada);
        assert!(app2.avisos_de()[0].contains("recusou"));
        assert!(app2.reconectar_fonte_ams("a").unwrap_err().contains("já recusou"));
        assert_eq!(chamadas(&r), ["login a"]);
        drop(app2);

        // Outra execução: nem tenta. Cadastrar de novo com o mesmo id destrava.
        let (app3, r) = app(&pasta, &senhas);
        app3.carregar_fontes_ams();
        assert!(chamadas(&r).is_empty());
        assert!(app3.adicionar_fonte_ams(entrada("a", "ams.lab")).unwrap().conectada);
        assert_eq!(app3.fontes_ams_de().len(), 1);
        assert!(arquivo(&pasta).unwrap().contains("\"recusada\": false"));
    }

    #[test]
    fn senha_ausente_no_cofre_e_resolvida_regravando_a_credencial() {
        let pasta = Pasta::nova("sem-cofre");
        {
            let (app, _) = app(&pasta, &[]);
            app.adicionar_fonte_ams(entrada("ams-1", "ams.lab")).unwrap();
        }
        let (app, r) = app(&pasta, &[]);
        app.carregar_fontes_ams();
        // A tela acha o servidor pelo id entre aspas: o formato do aviso é contrato.
        let aviso = app.avisos_de()[0].clone();
        assert!(
            aviso.starts_with("fonte AMS 'ams-1' sem sessão: credencial ausente no cofre"),
            "{aviso}"
        );
        assert!(chamadas(&r).is_empty());

        let dto = app.adicionar_fonte_ams(regravacao("ams.lab", "senha-nova")).unwrap();
        assert!(dto.conectada && dto.motivo.is_none());
        assert_eq!(senha_no_cofre(&app), "senha-nova");
        assert_eq!(app.fontes_ams_de().len(), 1);
        assert_eq!(chamadas(&r), ["login ams-1"]);
    }

    #[test]
    fn regravar_conectada_so_troca_a_sessao_se_o_ams_aceitar() {
        let pasta = Pasta::nova("regravar");
        let (app, r) = app(&pasta, &[]);
        app.adicionar_fonte_ams(entrada("ams-1", "ams.lab")).unwrap();
        app.olts_ams_de("ams-1").unwrap();

        r.lock().unwrap().recusar = true;
        let e = app.adicionar_fonte_ams(regravacao("ams.lab", "errada")).unwrap_err();
        assert!(e.contains("recusou"), "{e}");
        assert!(app.fontes_ams_de()[0].conectada);
        assert_eq!(senha_no_cofre(&app), "senha-secreta");
        // Outro endereço não é troca de credencial.
        let e = app.adicionar_fonte_ams(regravacao("outro.lab", "senha-nova")).unwrap_err();
        assert!(e.contains("conectada"), "{e}");

        r.lock().unwrap().recusar = false;
        assert!(app.adicionar_fonte_ams(regravacao("ams.lab", "senha-nova")).unwrap().conectada);
        assert_eq!(senha_no_cofre(&app), "senha-nova");
        assert_eq!(app.fontes_ams_de().len(), 1);
        assert_eq!(
            chamadas(&r),
            ["login ams-1", "nes", "login ams-1", "login ams-1", "fechou"]
        );
        let fixado = Some("ab12".to_string());
        assert_eq!(r.lock().unwrap().certificados, [None, fixado.clone(), fixado]);
    }

    #[test]
    fn caminho_so_sai_do_formato_medido() {
        assert_eq!(
            caminho_legivel("NE:R1.S1.LT4.PON1.ONT122").as_deref(),
            Some("LT4 · PON 1 · ONT 122 (1/1/4/1/122)")
        );
        for ruim in ["", "NE", "NE:R1.S1.LT4.PON1", "NE:R1.S1.LT4.PON1.ONT2.X", "NE:S1.R1"] {
            assert_eq!(caminho_legivel(ruim), None, "{ruim}");
        }
    }
}
