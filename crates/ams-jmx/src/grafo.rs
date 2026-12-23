//! Grafo de objetos Java como o river o descreve.
//!
//! A identidade de instância (o que o river guarda no cache e reaproveita por referência) é o
//! índice do objeto na arena: dois `Texto` iguais em índices diferentes são duas instâncias.

use std::collections::HashSet;
use std::rc::Rc;

/// Valor primitivo. `Float`/`Double` guardam os bits, para ida e volta exata.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primitivo {
    Bool(bool),
    Byte(u8),
    Short(i16),
    Int(i32),
    Long(i64),
    Char(u16),
    Float(u32),
    Double(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Valor {
    Nulo,
    /// Campo declarado com tipo primitivo (vai cru, sem marcador).
    Prim(Primitivo),
    /// `java.lang.Long` e afins (marcador + valor; não entra no cache de instâncias).
    Caixa(Primitivo),
    /// Objeto da arena.
    Ref(usize),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Classe {
    /// Classe que o protocolo identifica por um byte (`Object`, `String`, `int`…).
    Basica(u8),
    Serializavel(DescritorClasse),
    Enumeracao(String),
    Matriz(Rc<Classe>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct DescritorClasse {
    pub nome: String,
    pub suid: i64,
    pub tem_write_object: bool,
    /// Na ordem do fio (o river ordena por nome).
    pub campos: Vec<Campo>,
    /// Outra `Serializavel`, ou `Basica(Object)` quando a superclasse não é serializável.
    pub superclasse: Rc<Classe>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Campo {
    pub nome: String,
    pub tipo: Rc<Classe>,
    pub nao_compartilhado: bool,
}

/// Dados de um nível da hierarquia serializável.
#[derive(Debug, PartialEq, Eq)]
pub struct Parte {
    /// Um valor por campo do descritor, na mesma ordem.
    pub campos: Vec<Valor>,
    /// O que o `writeObject` próprio gravou além dos campos (vazio se a classe não tem um).
    pub proprios: Vec<Item>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Item {
    /// Primitivos agrupados em um bloco (as fronteiras são preservadas).
    Bloco(Vec<u8>),
    Objeto(Valor),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Objeto {
    Texto(String),
    Instancia {
        classe: Rc<Classe>,
        /// Da superclasse mais alta para a própria classe.
        partes: Vec<Parte>,
    },
    Enumeracao {
        classe: Rc<Classe>,
        constante: String,
    },
    /// `ArrayList`/`LinkedList`, que o river trata sem descritor de classe.
    Colecao {
        tipo: u8,
        itens: Vec<Valor>,
    },
    /// Listas/conjuntos/mapas unitários e vazios de `java.util.Collections`.
    Involucro {
        id: u8,
        itens: Vec<Valor>,
    },
    Matriz {
        componente: Rc<Classe>,
        itens: Vec<Valor>,
    },
    MatrizPrimitiva {
        tipo: u8,
        quantos: usize,
        dados: Vec<u8>,
    },
}

/// Níveis serializáveis de uma classe, da superclasse mais alta para a própria.
pub fn hierarquia(classe: &Rc<Classe>) -> Vec<&DescritorClasse> {
    let mut niveis = Vec::new();
    let mut atual: &Classe = classe;
    while let Classe::Serializavel(d) = atual {
        niveis.push(d);
        atual = &d.superclasse;
    }
    niveis.reverse();
    niveis
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Grafo {
    pub objetos: Vec<Objeto>,
}

impl Grafo {
    pub fn inserir(&mut self, objeto: Objeto) -> Valor {
        self.objetos.push(objeto);
        Valor::Ref(self.objetos.len() - 1)
    }

    pub fn texto(&mut self, texto: &str) -> Valor {
        self.inserir(Objeto::Texto(texto.to_owned()))
    }

    pub fn obter(&self, v: Valor) -> Option<&Objeto> {
        match v {
            Valor::Ref(i) => self.objetos.get(i),
            _ => None,
        }
    }

    pub fn como_texto(&self, v: Valor) -> Option<&str> {
        match self.obter(v)? {
            Objeto::Texto(t) => Some(t),
            _ => None,
        }
    }

    pub fn nome_da_classe(&self, v: Valor) -> Option<&str> {
        let classe = match self.obter(v)? {
            Objeto::Instancia { classe, .. } | Objeto::Enumeracao { classe, .. } => classe,
            _ => return None,
        };
        match classe.as_ref() {
            Classe::Serializavel(d) => Some(&d.nome),
            Classe::Enumeracao(n) => Some(n),
            _ => None,
        }
    }

    /// Campo de uma instância, procurado da própria classe para as superclasses.
    pub fn campo(&self, v: Valor, nome: &str) -> Option<Valor> {
        let Objeto::Instancia { classe, partes } = self.obter(v)? else {
            return None;
        };
        hierarquia(classe)
            .into_iter()
            .zip(partes)
            .rev()
            .find_map(|(d, parte)| {
                let i = d.campos.iter().position(|c| c.nome == nome)?;
                parte.campos.get(i).copied()
            })
    }

    /// Elementos de uma lista ou matriz de objetos.
    pub fn itens(&self, v: Valor) -> Option<&[Valor]> {
        match self.obter(v)? {
            Objeto::Colecao { itens, .. }
            | Objeto::Involucro { itens, .. }
            | Objeto::Matriz { itens, .. } => Some(itens),
            _ => None,
        }
    }

    /// Como [`Grafo::campo`], para reescrever o valor.
    pub fn campo_mut(&mut self, v: Valor, nome: &str) -> Option<&mut Valor> {
        let Valor::Ref(i) = v else { return None };
        let Objeto::Instancia { classe, partes } = self.objetos.get_mut(i)? else {
            return None;
        };
        hierarquia(classe)
            .into_iter()
            .zip(partes)
            .rev()
            .find_map(|(d, parte)| {
                let i = d.campos.iter().position(|c| c.nome == nome)?;
                parte.campos.get_mut(i)
            })
    }

    /// Conteúdo de um recipiente: itens de lista/matriz, ou o que o `writeObject` de um conjunto,
    /// mapa ou subclasse de `ArrayList` gravou (em mapa, chave e valor alternados). Atravessa os
    /// invólucros de `java.util.Collections`. Vazio se `v` não for um recipiente.
    pub fn elementos(&self, v: Valor) -> Vec<Valor> {
        let mut atual = v;
        // Limite fixo: um invólucro que aponte para si não pode prender o laço.
        for _ in 0..4 {
            let involucro = self
                .nome_da_classe(atual)
                .is_some_and(|n| n.starts_with("java.util.Collections$"));
            if !involucro {
                break;
            }
            match self.campo(atual, "m").or_else(|| self.campo(atual, "c")) {
                Some(dentro) => atual = dentro,
                None => break,
            }
        }
        if let Some(itens) = self.itens(atual) {
            return itens.to_vec();
        }
        let Some(Objeto::Instancia { partes, .. }) = self.obter(atual) else {
            return Vec::new();
        };
        partes
            .iter()
            .flat_map(|p| &p.proprios)
            .filter_map(|item| match item {
                Item::Objeto(v) => Some(*v),
                Item::Bloco(_) => None,
            })
            .collect()
    }

    /// Filhos diretos de um objeto, na ordem do fio.
    fn filhos(&self, i: usize) -> Vec<Valor> {
        match &self.objetos[i] {
            Objeto::Instancia { partes, .. } => partes
                .iter()
                .flat_map(|p| {
                    p.campos
                        .iter()
                        .copied()
                        .chain(p.proprios.iter().filter_map(|item| match item {
                            Item::Objeto(v) => Some(*v),
                            Item::Bloco(_) => None,
                        }))
                })
                .collect(),
            Objeto::Colecao { itens, .. }
            | Objeto::Involucro { itens, .. }
            | Objeto::Matriz { itens, .. } => itens.clone(),
            _ => Vec::new(),
        }
    }

    /// Índices dos objetos alcançáveis a partir de `raiz`, na ordem do fio (ciclos visitados uma
    /// vez).
    pub fn alcancaveis(&self, raiz: Valor) -> Vec<usize> {
        let mut vistos = HashSet::new();
        let mut pilha = vec![raiz];
        let mut indices = Vec::new();
        while let Some(v) = pilha.pop() {
            let Valor::Ref(i) = v else { continue };
            if i >= self.objetos.len() || !vistos.insert(i) {
                continue;
            }
            indices.push(i);
            pilha.extend(self.filhos(i).into_iter().rev());
        }
        indices
    }

    /// Todos os textos alcançáveis a partir de `raiz`.
    pub fn textos_alcancaveis(&self, raiz: Valor) -> Vec<&str> {
        self.alcancaveis(raiz)
            .into_iter()
            .filter_map(|i| self.como_texto(Valor::Ref(i)))
            .collect()
    }

    /// Árvore legível, para diagnosticar uma resposta de formato ainda não mapeado.
    pub fn descrever(&self, raiz: Valor) -> String {
        let mut saida = String::new();
        self.linha(raiz, "", 0, &mut HashSet::new(), &mut saida);
        saida
    }

    fn linha(
        &self,
        v: Valor,
        rotulo: &str,
        nivel: usize,
        vistos: &mut HashSet<usize>,
        saida: &mut String,
    ) {
        let recuo = "  ".repeat(nivel);
        let descricao = match v {
            Valor::Nulo => "null".to_owned(),
            Valor::Prim(p) | Valor::Caixa(p) => format!("{p:?}"),
            Valor::Ref(i) => match self.objetos.get(i) {
                None => "referência inválida".to_owned(),
                Some(Objeto::Texto(t)) => format!("\"{t}\""),
                Some(Objeto::Enumeracao { constante, .. }) => {
                    format!("{}.{constante}", self.nome_da_classe(v).unwrap_or("?"))
                }
                Some(Objeto::Instancia { .. }) => {
                    self.nome_da_classe(v).unwrap_or("?").to_owned()
                }
                Some(Objeto::Colecao { itens, .. }) => format!("lista[{}]", itens.len()),
                Some(Objeto::Involucro { id, .. }) => format!("Collections(0x{id:02x})"),
                Some(Objeto::Matriz { itens, .. }) => format!("matriz[{}]", itens.len()),
                Some(Objeto::MatrizPrimitiva { quantos, .. }) => {
                    format!("matriz primitiva[{quantos}]")
                }
            },
        };
        saida.push_str(&format!("{recuo}{rotulo}{descricao}\n"));
        let Valor::Ref(i) = v else { return };
        if nivel >= 8 || i >= self.objetos.len() || !vistos.insert(i) {
            return;
        }
        if let Objeto::Instancia { classe, partes } = &self.objetos[i] {
            for (d, parte) in hierarquia(classe).into_iter().zip(partes) {
                for (campo, valor) in d.campos.iter().zip(&parte.campos) {
                    let rotulo = format!("{}: ", campo.nome);
                    self.linha(*valor, &rotulo, nivel + 1, vistos, saida);
                }
                for item in &parte.proprios {
                    if let Item::Objeto(valor) = item {
                        self.linha(*valor, "- ", nivel + 1, vistos, saida);
                    }
                }
            }
        } else {
            for filho in self.filhos(i) {
                self.linha(filho, "- ", nivel + 1, vistos, saida);
            }
        }
    }
}
