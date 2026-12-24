//! Condução da conversa sobre um fluxo qualquer (`Read + Write`): fase aberta, autenticação,
//! canal e chamada JMX. Os testes usam um fluxo roteirizado, sem socket.

use std::io::{Read, Write};

use crate::remoting::{self as r, CapsServidor};
use crate::wire::{escrever_quadro, ler_quadro, Leitor};
use crate::{jmx, protocolo, Erro, Resultado};

const MAX_MENSAGEM: usize = 8 << 20;

/// Próximo quadro útil: responde keep-alive e transforma fechamento em erro.
fn receber<S: Read + Write>(s: &mut S) -> Resultado<Vec<u8>> {
    loop {
        let q = ler_quadro(s)?;
        match q[0] {
            r::CONNECTION_ALIVE => {
                let mut ack = [0u8; 80];
                ack[0] = r::CONNECTION_ALIVE_ACK;
                escrever_quadro(s, &ack)?;
            }
            r::CONNECTION_ALIVE_ACK => {}
            r::CONNECTION_CLOSE => return Err(protocolo("o servidor fechou a conexão")),
            _ => return Ok(q),
        }
    }
}

/// Envia as nossas capacidades e lê as do servidor (ignora saudação repetida).
pub fn trocar_capacidades<S: Read + Write>(s: &mut S) -> Resultado<CapsServidor> {
    escrever_quadro(s, &r::capacidades_cliente())?;
    loop {
        let q = receber(s)?;
        if q[0] != r::GREETING {
            return r::ler_capacidades(&q);
        }
    }
}

/// Tudo que acontece em claro. Na volta `Ok`, o próximo byte do fluxo é o handshake TLS.
/// Devolve o nome do servidor e as capacidades anunciadas em claro.
pub fn ate_starttls<S: Read + Write>(s: &mut S) -> Resultado<(Option<String>, CapsServidor)> {
    let nome = r::ler_saudacao(&receber(s)?)?;
    let caps = trocar_capacidades(s)?;
    if !caps.starttls {
        // Sem isto a senha iria em claro (PLAIN): não há alternativa aceitável.
        return Err(protocolo("o servidor não ofereceu STARTTLS; abortado"));
    }
    escrever_quadro(s, &[r::STARTTLS])?;
    let q = receber(s)?;
    if q[0] != r::STARTTLS {
        return Err(protocolo(format!(
            "esperava STARTTLS, veio opcode 0x{:02x}",
            q[0]
        )));
    }
    Ok((nome, caps))
}

/// SASL PLAIN, uma única tentativa. Chamar somente dentro do TLS.
pub fn autenticar<S: Read + Write>(
    s: &mut S,
    caps: &CapsServidor,
    usuario: &str,
    senha: &str,
) -> Resultado<()> {
    if caps.versao < 1 || !caps.mecanismos.iter().any(|m| m == "PLAIN") {
        return Err(protocolo(format!(
            "sem PLAIN/versão 1: versão {} mecanismos {:?}",
            caps.versao, caps.mecanismos
        )));
    }
    escrever_quadro(s, &r::pedido_plain(usuario, senha))?;
    let q = receber(s)?;
    match q[0] {
        r::AUTH_COMPLETE => Ok(()),
        r::AUTH_REJECTED => Err(Erro::Recusado(format!(
            "o AMS recusou usuário/senha; NÃO repetir (bloqueio de conta). {}",
            texto_da_recusa(&q[1..])
        ))),
        r::AUTH_CHALLENGE => Err(protocolo("desafio inesperado para PLAIN")),
        o => Err(protocolo(format!("opcode 0x{o:02x} durante a autenticação"))),
    }
}

/// O que o servidor mandou junto do `AUTH_REJECTED`, se mandou algo (é o que diz o motivo).
fn texto_da_recusa(resto: &[u8]) -> String {
    let texto: String = String::from_utf8_lossy(resto)
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect();
    match texto.trim() {
        "" => "AUTH_REJECTED sem texto".into(),
        t => format!("Texto do servidor: {t}"),
    }
}

/// Canal Remoting aberto. `id` tem o bit alto ligado. `S` pode ser o próprio fluxo (sessão que
/// fica aberta, [`crate::cliente`]) ou `&mut fluxo` (chamada única).
pub struct Canal<S> {
    s: S,
    id: u32,
    proxima: u16,
}

impl<S: Read + Write> Canal<S> {
    /// O fluxo por baixo do canal (para avisar o fechamento).
    pub fn fluxo(&mut self) -> &mut S {
        &mut self.s
    }

    pub fn abrir(mut s: S, id: u32, servico: &str) -> Resultado<Self> {
        let id = id | 0x8000_0000;
        escrever_quadro(&mut s, &r::abrir_canal(id, servico))?;
        let q = receber(&mut s)?;
        let mut l = Leitor::novo(&q);
        let opcode = l.u8()?;
        let recebido = r::canal_recebido(&mut l)?;
        match opcode {
            r::CHANNEL_OPEN_ACK if recebido == id => Ok(Canal { s, id, proxima: 2 }),
            r::SERVICE_ERROR => Err(protocolo(format!(
                "canal \"{servico}\" recusado: {}",
                String::from_utf8_lossy(l.resto())
            ))),
            o => Err(protocolo(format!(
                "resposta à abertura do canal: opcode 0x{o:02x} canal {recebido:08x}"
            ))),
        }
    }

    /// Envia uma mensagem curta (cabe num quadro).
    pub fn enviar(&mut self, conteudo: &[u8]) -> Resultado<()> {
        let mensagem = self.proxima;
        self.proxima = self.proxima.wrapping_add(2);
        let q = r::dados(self.id, mensagem, r::FLAG_NOVA | r::FLAG_EOF, conteudo);
        escrever_quadro(&mut self.s, &q)
    }

    /// Junta os quadros de uma mensagem do servidor, devolvendo janela e confirmando o fim.
    pub fn receber(&mut self) -> Resultado<Vec<u8>> {
        let mut atual: Option<u16> = None;
        let mut total = Vec::new();
        loop {
            let q = receber(&mut self.s)?;
            let mut l = Leitor::novo(&q);
            let opcode = l.u8()?;
            match opcode {
                r::MESSAGE_DATA => {}
                // Janela/fechamento das mensagens que nós enviamos: nada a fazer.
                r::MESSAGE_WINDOW_OPEN | r::MESSAGE_CLOSE => continue,
                r::CHANNEL_CLOSED | r::CHANNEL_SHUTDOWN_WRITE => {
                    return Err(protocolo("o servidor fechou o canal"))
                }
                o => return Err(protocolo(format!("opcode 0x{o:02x} no canal"))),
            }
            if r::canal_recebido(&mut l)? != self.id {
                continue;
            }
            let mensagem = l.u16()?;
            let flags = l.u8()?;
            if flags & r::FLAG_NOVA != 0 {
                atual = Some(mensagem);
                total.clear();
            } else if atual != Some(mensagem) {
                continue;
            }
            if flags & r::FLAG_CANCELADA != 0 {
                return Err(protocolo("mensagem cancelada pelo servidor"));
            }
            let parte = l.resto();
            total.extend_from_slice(parte);
            if total.len() > MAX_MENSAGEM {
                return Err(protocolo("mensagem grande demais"));
            }
            if flags & r::FLAG_EOF != 0 {
                escrever_quadro(&mut self.s, &r::fechar_mensagem(self.id, mensagem))?;
                return Ok(total);
            }
            if !parte.is_empty() {
                let janela = r::abrir_janela(self.id, mensagem, parte.len() as u32);
                escrever_quadro(&mut self.s, &janela)?;
            }
        }
    }
}

/// Correlação do `invoke` (o `BEGIN` usa a 1).
pub const CORRELACAO_INVOKE: u32 = 2;

/// Acima disto a mensagem precisaria ser partida em quadros, o que ainda não fazemos.
pub const MAX_ENVIO: usize = 4096;

/// Abre o canal `jmx`, negocia a v2 e executa uma operação sem argumentos.
/// `conectou` é chamado quando a conexão JMX está pronta, antes do `invoke`.
pub fn invocar<S: Read + Write>(
    s: &mut S,
    id_canal: u32,
    objeto: &str,
    operacao: &str,
    conectou: &mut dyn FnMut(),
) -> Resultado<jmx::Resposta> {
    let pedido = jmx::invocar_sem_argumentos(CORRELACAO_INVOKE, objeto, operacao)?;
    invocar_mensagem(s, id_canal, &pedido, conectou)
}

/// Como [`invocar`], com a mensagem `invoke` já montada (correlação [`CORRELACAO_INVOKE`]).
pub fn invocar_mensagem<S: Read + Write>(
    s: &mut S,
    id_canal: u32,
    pedido: &[u8],
    conectou: &mut dyn FnMut(),
) -> Resultado<jmx::Resposta> {
    if pedido.len() > MAX_ENVIO {
        return Err(protocolo(format!("pedido de {} bytes", pedido.len())));
    }
    let mut canal = abrir_jmx(&mut *s, id_canal)?;
    conectou();

    canal.enviar(pedido)?;
    jmx::ler_invocacao(&canal.receber()?, CORRELACAO_INVOKE)
}

/// Abre o canal `jmx`, negocia a v2 e faz o `BEGIN`. O canal devolvido aceita vários `invoke`
/// (um por vez).
pub fn abrir_jmx<S: Read + Write>(s: S, id_canal: u32) -> Resultado<Canal<S>> {
    let mut canal = Canal::abrir(s, id_canal, jmx::CANAL)?;

    let mut versoes = jmx::ler_saudacao(&canal.receber()?)?;
    if versoes.contains(&0) {
        canal.enviar(&jmx::resposta_versao_zero())?;
        versoes = jmx::ler_saudacao(&canal.receber()?)?;
    }
    if !versoes.contains(&2) {
        return Err(protocolo(format!("servidor sem remoting-jmx v2: {versoes:?}")));
    }
    canal.enviar(&jmx::escolher_v2())?;
    if !canal.receber()?.starts_with(b"JMX") {
        return Err(protocolo("boas-vindas JMX inválidas"));
    }

    canal.enviar(&jmx::iniciar(1))?;
    if !jmx::ler_inicio(&canal.receber()?, 1)?.sucesso {
        return Err(protocolo("BEGIN recusado"));
    }
    Ok(canal)
}

/// Avisa o fechamento, para o AMS liberar a sessão.
pub fn encerrar<S: Read + Write>(s: &mut S) -> Resultado<()> {
    escrever_quadro(s, &[r::CONNECTION_CLOSE])
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::Cursor;

    /// Fluxo roteirizado: lê o que o "servidor" preparou e guarda o que escrevemos.
    struct Roteiro {
        entrada: Cursor<Vec<u8>>,
        saida: Vec<u8>,
    }

    impl Roteiro {
        fn novo(quadros: &[Vec<u8>]) -> Self {
            let mut entrada = Vec::new();
            for q in quadros {
                escrever_quadro(&mut entrada, q).unwrap();
            }
            Roteiro {
                entrada: Cursor::new(entrada),
                saida: Vec::new(),
            }
        }

        fn enviados(&self) -> Vec<Vec<u8>> {
            let mut resto = self.saida.as_slice();
            let mut v = Vec::new();
            while !resto.is_empty() {
                v.push(ler_quadro(&mut resto).unwrap());
            }
            v
        }
    }

    impl Read for Roteiro {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            self.entrada.read(b)
        }
    }

    impl Write for Roteiro {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.saida.extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn caps_plain() -> CapsServidor {
        CapsServidor {
            versao: 1,
            starttls: false,
            mecanismos: vec!["PLAIN".into()],
        }
    }

    #[test]
    fn fase_aberta_ate_o_starttls() {
        let mut s = Roteiro::novo(&[vec![0, 0, 1, b'x'], vec![1, 0, 1, 1, 2, 0], vec![7]]);
        let (nome, caps) = ate_starttls(&mut s).unwrap();
        assert_eq!(nome.as_deref(), Some("x"));
        assert!(caps.starttls);
        assert_eq!(s.enviados(), [r::capacidades_cliente(), vec![7]]);
    }

    #[test]
    fn sem_starttls_nao_continua() {
        let mut s = Roteiro::novo(&[vec![0], vec![1, 0, 1, 1]]);
        assert!(ate_starttls(&mut s).is_err());
    }

    #[test]
    fn recusa_de_credencial_e_uma_tentativa_so() {
        let mut s = Roteiro::novo(&[vec![6]]);
        let e = autenticar(&mut s, &caps_plain(), "u", "s").unwrap_err();
        assert!(matches!(e, Erro::Recusado(_)));
        assert_eq!(s.enviados().len(), 1);
        assert!(e.to_string().contains("sem texto") && !e.limite_de_sessoes(), "{e}");
    }

    #[test]
    fn texto_da_recusa_chega_ao_erro_e_separa_limite_de_sessoes() {
        for (texto, limite) in [
            ("Max number of sessions reached", true),
            ("SESSION LIMIT exceeded", true),
            ("invalid password", false),
            ("session expired", false),
        ] {
            let mut quadro = vec![6];
            quadro.extend_from_slice(texto.as_bytes());
            let mut s = Roteiro::novo(&[quadro]);
            let e = autenticar(&mut s, &caps_plain(), "u", "s").unwrap_err();
            assert!(e.to_string().contains(texto), "{e}");
            assert_eq!(e.limite_de_sessoes(), limite, "{texto}");
        }
    }

    #[test]
    fn chamada_jmx_completa_com_resposta_em_duas_partes() {
        let id: u32 = 0x8000_0005;
        // O servidor escreve o id com o bit alto desligado.
        let fio = id ^ 0x8000_0000;
        let msg = |m: u16, flags: u8, c: &[u8]| r::dados(fio, m, flags, c);
        let mut ack = vec![r::CHANNEL_OPEN_ACK];
        ack.extend_from_slice(&fio.to_be_bytes());
        ack.push(0);
        let mut alive = vec![r::CONNECTION_ALIVE];
        alive.resize(80, 0);
        let mut s = Roteiro::novo(&[
            ack,
            msg(10, 3, b"JMX\x00\x00\x00\x01\x02\x00"),
            alive,
            msg(12, 3, b"JMX"),
            msg(14, 3, &[0xF1, 0, 0, 0, 1, 0, 8, 0, 1, b'c']),
            msg(16, r::FLAG_NOVA, &[0x8C, 0, 0, 0, 2, 0]),
            msg(16, r::FLAG_EOF, &[4, 0xAB]),
        ]);
        let mut conectado = false;
        let resposta = invocar(&mut s, id, "d:k=v", "op", &mut || conectado = true).unwrap();
        assert!(conectado);
        assert!(resposta.sucesso);
        assert_eq!((resposta.tipo, resposta.corpo), (4, vec![0xAB]));
        let enviados = s.enviados();
        assert!(enviados.contains(&r::abrir_janela(id, 16, 6)));
        assert!(enviados.contains(&r::fechar_mensagem(id, 16)));
        assert!(enviados.iter().any(|q| q[0] == r::CONNECTION_ALIVE_ACK));
    }
}
