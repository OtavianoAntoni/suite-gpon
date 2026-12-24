//! Sessão que fica aberta com o AMS: um login, várias leituras, um fechamento.
//!
//! **R1 no desenho:** as únicas leituras públicas são a lista de NEs (uma resposta curta, medida),
//! a busca de ONT **dentro de um NE** por serial ou alias (`queryData` com `m_neIds` de um item e
//! teto de resultados), o serial exato no servidor (`findCustomers`), o NE de **um** agente
//! (`findAgentParent`), a leitura de **uma** ONT pelo id completo (`queryByMObjectId`) e, para a
//! árvore PON > ONU, as ONTs e o FDB de **um** NE ([`crate::lista`], uma consulta com teto).
//!
//! **Não medido ao vivo:** vários `invoke` no mesmo canal (é o que o cliente Java faz), o tempo de
//! inatividade até o AMS derrubar a sessão e o formato da resposta de `queryByMObjectId`.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use native_tls::TlsStream;

use crate::argumentos::TipoMo;
use crate::busca::Operador;
use crate::consulta::{self, Achado, Consulta, Pedir};
use crate::lista::{self, LeituraNe, MacDoNe, OntDoNe};
use crate::sessao::{self, Canal};
use crate::{busca, jmx, ne, protocolo, tls, Erro, Resultado};

pub const PORTA: u16 = 9999;
/// Atributos SMA medidos ao vivo (23/12/2026).
pub const ATRIBUTO_SERIAL: &str = consulta::ATRIBUTO_SERIAL;
pub const ATRIBUTO_ALIAS1: &str = "bponOntSubscriberId1";
pub const ATRIBUTO_ALIAS2: &str = "bponOntSubscriberId2";
pub const ATRIBUTO_LOC_ID: &str = "bponOntSubscriberLocId";
/// O que se pede de volta em toda busca.
pub const ATRIBUTOS_ONT: [&str; 4] = [
    ATRIBUTO_SERIAL,
    ATRIBUTO_ALIAS1,
    ATRIBUTO_ALIAS2,
    ATRIBUTO_LOC_ID,
];
/// Teto de resultados de uma busca.
pub const MAX_ACHADOS: u32 = 20;

/// Atributos SMA que a tela mostra com nome próprio **se vierem** (ordem = preferência). Estão na
/// lista de `getSmaAttributes` deste AMS, mas **não** em [`ATRIBUTOS_ONT`]: pedi-los não foi medido.
pub const ATRIBUTOS_IP_GERENCIA: [&str; 2] = ["gponOntIpHostIpAddress", "eponOntMngIpAddr"];
pub const ATRIBUTOS_MAC: [&str; 2] = ["eponOntMacAddress", "eponOntMACAddressPseudo"];
pub const ATRIBUTOS_AUTH_LOGICO: [&str; 2] = ["bponOntLogicalAuthID", "eponOntLogicalAuthID"];

/// Família de um atributo SMA, só para agrupar na tela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Familia {
    Cadastro,
    SipVoip,
    Pots,
    IpMac,
    Resto,
}

impl Familia {
    /// Ordem de exibição.
    pub const TODAS: [Familia; 5] = [
        Familia::Cadastro,
        Familia::SipVoip,
        Familia::Pots,
        Familia::IpMac,
        Familia::Resto,
    ];

    pub fn rotulo(self) -> &'static str {
        match self {
            Familia::Cadastro => "cadastro",
            Familia::SipVoip => "SIP/VoIP",
            Familia::Pots => "POTS",
            Familia::IpMac => "IP/MAC",
            Familia::Resto => "resto",
        }
    }

    /// Pelo nome do atributo. Nome desconhecido cai em [`Familia::Resto`], nunca some.
    pub fn de(atributo: &str) -> Familia {
        let n = atributo.to_ascii_lowercase();
        let tem = |trechos: &[&str]| trechos.iter().any(|t| n.contains(t));
        // A ordem importa: `bponPotsPortSipUsername` é SIP, não POTS.
        if tem(&["sip", "voip", "pricas", "accterminat", "eponvoice"]) {
            Familia::SipVoip
        } else if tem(&["pots"]) {
            Familia::Pots
        } else if tem(&["ipaddr", "ipaddress", "macaddress", "fdbuseraddress"]) {
            Familia::IpMac
        } else if tem(&[
            "bponont",
            "eponont",
            "ontserial",
            "discovont",
            "subscriber",
            "customerid",
            "label",
            "latitude",
            "longitude",
            "syslocation",
            "hdminfo",
            "cpeserial",
        ]) {
            Familia::Cadastro
        } else {
            Familia::Resto
        }
    }
}

const PRAZO_CONEXAO: Duration = Duration::from_secs(8);
const PRAZO_RESPOSTA: Duration = Duration::from_secs(30);

/// Um NE do inventário do AMS.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NeAms {
    pub ne_id: i64,
    pub nome: String,
    pub pap: i64,
}

/// `Ocorrencia` do `findCustomers` → `Achado` da camada de consulta.
///
/// O `findCustomers` **não** traz `friendlyName` nem `neId` de inventário: o `elementNr` do `moid`
/// (id interno do NE no AMS, que **não** é o `neId`) entra como atributo, com esse nome, para a tela
/// poder dizer onde a ONT está sem inventar NE.
fn de_ocorrencia(o: busca::Ocorrencia) -> Achado {
    let busca::Ocorrencia { serial, moid, atributos } = o;
    let mut pares: Vec<(String, String)> = atributos.into_iter().map(|a| (a.nome, a.valor)).collect();
    if let Some(m) = &moid {
        pares.push(("elementNr".to_string(), m.element_nr.to_string()));
    }
    if let Some(s) = serial {
        if !pares.iter().any(|(n, _)| n == ATRIBUTO_SERIAL) {
            pares.push((ATRIBUTO_SERIAL.to_string(), s));
        }
    }
    Achado { moid, nome_amigavel: None, ne_id: None, atributos: pares }
}

/// Serial como o AMS grava: maiúsculas, sem `:` (o NE e o AMS mostram `ALCL:XXXXXXXX`).
pub fn normalizar_serial(texto: &str) -> Resultado<String> {
    let serial: String = texto
        .trim()
        .chars()
        .filter(|c| *c != ':')
        .collect::<String>()
        .to_ascii_uppercase();
    if (8..=32).contains(&serial.len()) && serial.bytes().all(|b| b.is_ascii_alphanumeric()) {
        Ok(serial)
    } else {
        Err(protocolo(
            "serial inválido: 8 a 32 letras/dígitos (ex.: ALCL e 8 hexadecimais)",
        ))
    }
}

/// Trecho de alias: sem curinga (o `LIKE` do AMS já casa o trecho) e com o mínimo de 3 letras ou
/// dígitos.
pub fn normalizar_alias(texto: &str) -> Resultado<String> {
    let alias = texto.trim();
    let letras = alias.chars().filter(|c| c.is_alphanumeric()).count();
    let proibido = alias
        .chars()
        .any(|c| c.is_control() || matches!(c, '%' | '*' | '?'));
    if letras < 3 || alias.chars().count() > 64 || proibido {
        return Err(protocolo(
            "alias inválido: ao menos 3 letras/dígitos, até 64 caracteres, sem % * ?",
        ));
    }
    Ok(alias.to_owned())
}

/// Um canal `jmx` já aberto.
pub struct Cliente<S: Read + Write = TlsStream<TcpStream>> {
    canal: Canal<S>,
    correlacao: u32,
    /// `false` depois de erro de E/S ou protocolo: o fluxo pode estar no meio de uma resposta.
    viva: bool,
    certificado: String,
}

impl Cliente {
    /// TCP → STARTTLS → TLS → SASL PLAIN → canal JMX. **Uma** tentativa de login;
    /// [`Erro::Recusado`] não se repete. Com `certificado`, a impressão SHA-256 tem de ser a mesma
    /// (conferida antes de a senha sair).
    pub fn conectar(
        host: &str,
        porta: u16,
        usuario: &str,
        senha: &str,
        certificado: Option<&str>,
    ) -> Resultado<Self> {
        let endereco = (host, porta)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| protocolo("host sem endereço"))?;
        let mut tcp = TcpStream::connect_timeout(&endereco, PRAZO_CONEXAO)?;
        tcp.set_read_timeout(Some(PRAZO_RESPOSTA))?;
        tcp.set_write_timeout(Some(PRAZO_RESPOSTA))?;
        tcp.set_nodelay(true)?;

        sessao::ate_starttls(&mut tcp)?;
        let (mut fluxo, impressao) = tls::subir(tcp, host, certificado)?;
        let caps = sessao::trocar_capacidades(&mut fluxo)?;
        sessao::autenticar(&mut fluxo, &caps, usuario, senha)?;
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(1);
        // Se o canal não abrir, o socket cai junto com o `fluxo`.
        let canal = sessao::abrir_jmx(fluxo, id)?;
        Ok(Cliente::sobre(canal, impressao))
    }
}

impl<S: Read + Write> Cliente<S> {
    fn sobre(canal: Canal<S>, certificado: String) -> Self {
        // A correlação 1 foi a do `BEGIN`.
        Cliente {
            canal,
            correlacao: sessao::CORRELACAO_INVOKE,
            viva: true,
            certificado,
        }
    }

    pub fn viva(&self) -> bool {
        self.viva
    }

    /// Impressão SHA-256 do certificado apresentado.
    pub fn certificado(&self) -> &str {
        &self.certificado
    }

    fn chamar(&mut self, montar: impl FnOnce(u32) -> Resultado<Vec<u8>>) -> Resultado<Vec<u8>> {
        if !self.viva {
            return Err(protocolo("a sessão com o AMS caiu; reconecte"));
        }
        let correlacao = self.correlacao;
        // Erro de montagem (entrada recusada) não toca no fio nem derruba a sessão.
        let pedido = montar(correlacao)?;
        if pedido.len() > sessao::MAX_ENVIO {
            return Err(protocolo(format!("pedido de {} bytes", pedido.len())));
        }
        self.correlacao = correlacao.wrapping_add(1);
        let resposta = self
            .canal
            .enviar(&pedido)
            .and_then(|()| self.canal.receber())
            .and_then(|m| jmx::ler_invocacao(&m, correlacao));
        match resposta {
            Ok(r) if r.sucesso => Ok(r.corpo),
            Ok(r) => Err(Erro::Servidor(
                busca::descrever_excecao(&r.corpo)
                    .unwrap_or_else(|_| "exceção não decodificada".into()),
            )),
            Err(e) => {
                self.viva = false;
                Err(e)
            }
        }
    }

    /// `getNeNamesCache`: todos os NEs numa resposta só.
    pub fn listar_nes(&mut self) -> Resultado<Vec<NeAms>> {
        let corpo = self.chamar(|c| jmx::invocar_sem_argumentos(c, ne::OBJETO, ne::OPERACAO))?;
        let nes: Vec<NeAms> = ne::nomes_com_pap(&corpo)?
            .into_iter()
            .map(|(ne_id, nome, pap)| NeAms { ne_id, nome, pap })
            .collect();
        if nes.is_empty() {
            return Err(protocolo(
                "a lista de NEs veio vazia ou num formato não mapeado",
            ));
        }
        Ok(nes)
    }

    fn consultar(
        &mut self,
        ne_id: i64,
        atributo: &str,
        valor: &str,
        operador: Operador,
    ) -> Resultado<Vec<Achado>> {
        let consulta = Consulta {
            atributo,
            valor,
            operador,
            ver: &ATRIBUTOS_ONT,
            pedir: Pedir::Nomeados,
            ne_id: Some(ne_id),
            maximo: MAX_ACHADOS,
        };
        let corpo =
            self.chamar(|c| consulta::mensagem_pura(&consulta, consulta::OBJETO_SMA, c))?;
        Ok(consulta::achados(&corpo)?.itens)
    }

    /// ONT do NE `ne_id` com exatamente este serial.
    pub fn buscar_serial(&mut self, ne_id: i64, serial: &str) -> Resultado<Vec<Achado>> {
        let serial = normalizar_serial(serial)?;
        self.consultar(ne_id, ATRIBUTO_SERIAL, &serial, Operador::Igual)
    }

    /// ONT com exatamente este serial em **qualquer NE do servidor** (sem escolher OLT).
    ///
    /// É o `SmaService.findCustomers` com `EQUAL bponOntSerialNumber` e **sem** `neIds` — caminho
    /// medido ao vivo em 23/12/2026 (1 ONT, ~6 s). Não usa `queryData` sem `neIds`: seria varredura
    /// no servidor, com custo não medido (R1).
    pub fn buscar_serial_servidor(&mut self, serial: &str) -> Resultado<Vec<Achado>> {
        let serial = normalizar_serial(serial)?;
        let corpo = self.chamar(|c| {
            busca::mensagem(&serial, Operador::Igual, busca::Alvo::Sma, c)
        })?;
        Ok(busca::achados(&corpo)?
            .itens
            .into_iter()
            .map(de_ocorrencia)
            .collect())
    }

    /// `neId` do NE dono do agente `element_nr` (o `elementNr` de um `moid`). Uma leitura curta, de
    /// um id só (`neListService.findAgentParent`, medido em 24/12/2026).
    pub fn ne_do_agente(&mut self, element_nr: u32) -> Resultado<Option<i64>> {
        let corpo = self.chamar(|c| ne::mensagem_pai(element_nr, c))?;
        ne::ne_do_pai(&corpo)
    }

    /// ONTs do NE `ne_id` cujo alias 1 ou 2 contém o trecho. São duas consultas (a condição `OR`
    /// não foi medida), sem repetir a ONT que casar nas duas.
    pub fn buscar_alias(&mut self, ne_id: i64, trecho: &str) -> Resultado<Vec<Achado>> {
        let trecho = normalizar_alias(trecho)?;
        let mut achados = self.consultar(ne_id, ATRIBUTO_ALIAS1, &trecho, Operador::Like)?;
        for item in self.consultar(ne_id, ATRIBUTO_ALIAS2, &trecho, Operador::Like)? {
            let repetido = item.moid.is_some()
                && achados.iter().any(|a| {
                    a.moid.as_ref().map(|m| &m.texto) == item.moid.as_ref().map(|m| &m.texto)
                });
            if !repetido {
                achados.push(item);
            }
        }
        Ok(achados)
    }

    /// Todas as ONTs (`service=ont`) do NE `ne_id`, numa consulta só, com teto. Zero linhas é erro.
    pub fn listar_onts_do_ne(&mut self, ne_id: i64) -> Resultado<LeituraNe<OntDoNe>> {
        let corpo = self.chamar(|c| {
            lista::mensagem(TipoMo::ONT, ATRIBUTO_SERIAL, &ATRIBUTOS_ONT, ne_id, c)
        })?;
        lista::onts(&corpo, ne_id)
    }

    /// MACs aprendidos (FDB GPON) no NE `ne_id`, numa consulta só, com teto.
    pub fn listar_fdb_do_ne(&mut self, ne_id: i64) -> Resultado<LeituraNe<MacDoNe>> {
        let corpo = self.chamar(|c| {
            let atributo = lista::ATRIBUTO_FDB_MAC;
            lista::mensagem(TipoMo::GPON_FDB, atributo, &[], ne_id, c)
        })?;
        lista::macs(&corpo, ne_id)
    }

    /// Uma ONT pelo id completo (`/elementNr=…/…/ontNr=N`). Vai ao `basicIdmQueryService`: o
    /// plugin de SMA não tem `queryByMObjectId` (MBeanInfo medido).
    pub fn detalhar_ont(&mut self, moid: &str) -> Resultado<Vec<Achado>> {
        let corpo = self.chamar(|c| {
            consulta::mensagem_por_id(
                consulta::OBJETO_IDM,
                TipoMo::ONT,
                moid,
                &ATRIBUTOS_ONT,
                c,
            )
        })?;
        Ok(consulta::achados(&corpo)?.itens)
    }
}

/// Fechar avisa o AMS (`CONNECTION_CLOSE`) para liberar a sessão.
impl<S: Read + Write> Drop for Cliente<S> {
    fn drop(&mut self) {
        // Melhor esforço: num fluxo quebrado a escrita só falha.
        let _ = sessao::encerrar(self.canal.fluxo());
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::remoting as r;
    use crate::wire::{escrever_quadro, ler_quadro};
    use std::cell::RefCell;
    use std::io::Cursor;
    use std::rc::Rc;

    #[test]
    fn familia_pelo_nome_do_atributo() {
        for (nome, familia) in [
            ("bponOntSubscriberLocId", Familia::Cadastro),
            ("bponOntLogicalAuthID", Familia::Cadastro),
            ("asamIfExtCustomerId", Familia::Cadastro),
            ("bponPotsPortSipUsername", Familia::SipVoip),
            ("VOIP_REGISTRAR", Familia::SipVoip),
            ("gponVoipServiceClientIpAddr", Familia::SipVoip),
            ("bponPotsPortCustomerInfo", Familia::Pots),
            ("gponOntIpHostIpAddress", Familia::IpMac),
            ("eponOntMngIpAddr", Familia::IpMac),
            ("eponOntMacAddress", Familia::IpMac),
            ("vlanMACAddressPseudo", Familia::IpMac),
            ("elementNr", Familia::Resto),
            ("atributoQueNaoExiste", Familia::Resto),
        ] {
            assert_eq!(Familia::de(nome), familia, "{nome}");
        }
    }

    #[test]
    fn serial_e_alias_sao_limpos_ou_recusados() {
        assert_eq!(
            normalizar_serial(" teste:000000a1 ").unwrap(),
            "TESTE000000A1"
        );
        for ruim in ["", "ABC", "TESTE000*", "TESTE%000001", "tem espaco 1"] {
            assert!(normalizar_serial(ruim).is_err(), "{ruim}");
        }
        assert_eq!(normalizar_alias("  abc-def ").unwrap(), "abc-def");
        for ruim in ["", "ab", "%%%abc", "abc*", "a?bc", "--"] {
            assert!(normalizar_alias(ruim).is_err(), "{ruim}");
        }
    }

    const ID: u32 = 0x8000_0001;

    struct Fluxo {
        entrada: Cursor<Vec<u8>>,
        saida: Rc<RefCell<Vec<u8>>>,
    }

    impl Read for Fluxo {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.entrada.read(b)
        }
    }

    impl Write for Fluxo {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.saida.borrow_mut().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// Canal aberto sobre um servidor roteirizado que responde as mensagens dadas.
    fn cliente(respostas: &[&[u8]]) -> (Cliente<Fluxo>, Rc<RefCell<Vec<u8>>>) {
        let fio = ID ^ 0x8000_0000;
        let mut ack = vec![r::CHANNEL_OPEN_ACK];
        ack.extend_from_slice(&fio.to_be_bytes());
        ack.push(0);
        let mut entrada = Vec::new();
        escrever_quadro(&mut entrada, &ack).unwrap();
        for (i, m) in respostas.iter().enumerate() {
            let q = r::dados(fio, i as u16 * 2 + 10, r::FLAG_NOVA | r::FLAG_EOF, m);
            escrever_quadro(&mut entrada, &q).unwrap();
        }
        let saida = Rc::new(RefCell::new(Vec::new()));
        let fluxo = Fluxo {
            entrada: Cursor::new(entrada),
            saida: Rc::clone(&saida),
        };
        let canal = Canal::abrir(fluxo, ID, jmx::CANAL).unwrap();
        (Cliente::sobre(canal, "ff".into()), saida)
    }

    fn quadros(saida: &[u8]) -> Vec<Vec<u8>> {
        let mut resto = saida;
        let mut v = Vec::new();
        while !resto.is_empty() {
            v.push(ler_quadro(&mut resto).unwrap());
        }
        v
    }

    #[test]
    fn busca_no_servidor_usa_find_customers_e_recusa_serial_ruim_antes_do_fio() {
        let (mut c, saida) = cliente(&[]);
        let antes = saida.borrow().len();
        assert!(c.buscar_serial_servidor("abc").is_err(), "serial curto é recusado");
        assert_eq!(saida.borrow().len(), antes, "entrada recusada não vai ao fio");

        // Serial válido: sai um `invoke` de `findCustomers` (o caminho medido sem `neIds`).
        assert!(c.buscar_serial_servidor("TESTE0000001").is_err(), "sem resposta roteirizada");
        let escrito = saida.borrow().clone();
        assert!(escrito.windows(13).any(|w| w == b"findCustomers"), "esperava findCustomers no fio");
    }

    #[test]
    fn excecao_do_servidor_mantem_a_sessao_e_o_fim_do_fluxo_derruba() {
        // Falha (desfecho 1) com corpo ilegível, na correlação 2.
        let (mut c, saida) = cliente(&[&[0x8C, 0, 0, 0, 2, 1, 3]]);
        assert!(matches!(c.listar_nes(), Err(Erro::Servidor(_))));
        assert!(c.viva());
        // Não há mais resposta: erro de E/S, sessão morta, e a chamada seguinte não escreve nada.
        assert!(matches!(c.listar_nes(), Err(Erro::Io(_))));
        assert!(!c.viva());
        let escritos = saida.borrow().len();
        assert!(c.listar_nes().is_err());
        assert_eq!(saida.borrow().len(), escritos);
    }

    #[test]
    fn entrada_recusada_nao_vai_ao_fio_e_o_drop_avisa_o_fechamento() {
        let (mut c, saida) = cliente(&[]);
        let antes = saida.borrow().len();
        assert!(c.buscar_serial(1, "abc").is_err());
        assert!(c.buscar_alias(1, "%%%").is_err());
        assert!(c.detalhar_ont("/elementNr=9").is_err(), "sem ontNr não passa");
        assert!(c.viva());
        assert_eq!(saida.borrow().len(), antes);
        drop(c);
        assert_eq!(quadros(&saida.borrow()).last(), Some(&vec![r::CONNECTION_CLOSE]));
    }
}
