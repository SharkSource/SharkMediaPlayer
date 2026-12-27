//! A fila de reprodução: ordem, repetição e ordem aleatória. Não toca nada.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Repetir {
    #[default]
    Nada,
    Tudo,
    Uma,
}

impl Repetir {
    pub fn seguinte(self) -> Self {
        match self {
            Self::Nada => Self::Tudo,
            Self::Tudo => Self::Uma,
            Self::Uma => Self::Nada,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Fila<T> {
    itens: Vec<T>,
    /// Em que ordem os itens tocam.
    ordem: Vec<usize>,
    /// Posição em `ordem`.
    atual: Option<usize>,
    aleatoria: bool,
    pub repetir: Repetir,
    semente: u64,
}

impl<T> Fila<T> {
    pub fn nova(semente: u64) -> Self {
        Self {
            itens: Vec::new(),
            ordem: Vec::new(),
            atual: None,
            aleatoria: false,
            repetir: Repetir::Nada,
            semente: semente | 1,
        }
    }

    pub fn itens(&self) -> &[T] {
        &self.itens
    }

    pub fn aleatoria(&self) -> bool {
        self.aleatoria
    }

    /// O número do item que está tocando.
    pub fn indice(&self) -> Option<usize> {
        self.atual.map(|p| self.ordem[p])
    }

    pub fn atual(&self) -> Option<&T> {
        self.indice().map(|i| &self.itens[i])
    }

    /// Troca tudo. Sem `inicio`, a ordem aleatória também sorteia a primeira.
    pub fn trocar(&mut self, itens: Vec<T>, inicio: Option<usize>) {
        self.itens = itens;
        self.ordem = (0..self.itens.len()).collect();
        self.atual = None;
        if self.itens.is_empty() {
            return;
        }
        if self.aleatoria {
            self.embaralhar(inicio);
            self.atual = Some(0);
        } else {
            self.atual = Some(inicio.unwrap_or(0).min(self.itens.len() - 1));
        }
    }

    pub fn limpar(&mut self) {
        self.trocar(Vec::new(), None);
    }

    /// Põe logo depois do item atual, mesmo na ordem aleatória.
    pub fn em_seguida(&mut self, novos: Vec<T>) {
        let onde = self.indice().map_or(self.itens.len(), |i| i + 1);
        let na_ordem = self.atual.map_or(self.ordem.len(), |p| p + 1);
        let n = novos.len();
        for i in &mut self.ordem {
            if *i >= onde {
                *i += n;
            }
        }
        self.itens.splice(onde..onde, novos);
        self.ordem.splice(na_ordem..na_ordem, onde..onde + n);
        self.comecar();
    }

    pub fn somar(&mut self, novos: Vec<T>) {
        let de = self.itens.len();
        self.itens.extend(novos);
        self.ordem.extend(de..self.itens.len());
        self.comecar();
    }

    fn comecar(&mut self) {
        if self.atual.is_none() && !self.itens.is_empty() {
            self.atual = Some(0);
        }
    }

    /// `true` quando o item tirado era o que tocava; o seguinte ocupa o lugar dele.
    pub fn tirar(&mut self, i: usize) -> bool {
        let Some(p) = self.ordem.iter().position(|&x| x == i) else {
            return false;
        };
        self.itens.remove(i);
        self.ordem.remove(p);
        for x in &mut self.ordem {
            if *x > i {
                *x -= 1;
            }
        }
        let tocava = self.atual == Some(p);
        self.atual = match self.atual {
            _ if self.ordem.is_empty() => None,
            Some(a) if p < a => Some(a - 1),
            Some(a) => Some(a.min(self.ordem.len() - 1)),
            None => None,
        };
        tocava
    }

    /// Muda um item de lugar na lista; o que toca continua o mesmo.
    pub fn mover(&mut self, de: usize, para: usize) {
        let n = self.itens.len();
        if de >= n || para >= n || de == para {
            return;
        }
        let item = self.itens.remove(de);
        self.itens.insert(para, item);
        let novo = |x: usize| match x {
            x if x == de => para,
            x if de < x && x <= para => x - 1,
            x if para <= x && x < de => x + 1,
            x => x,
        };
        if self.aleatoria {
            self.ordem.iter_mut().for_each(|x| *x = novo(*x));
        } else {
            // A ordem é a própria lista: só a posição de quem toca muda.
            self.atual = self.atual.map(novo);
        }
    }

    pub fn ir_para(&mut self, i: usize) {
        if let Some(p) = self.ordem.iter().position(|&x| x == i) {
            self.atual = Some(p);
        }
    }

    /// `sozinha`: a anterior acabou, em vez de o usuário pedir. Só então "repetir uma" vale.
    /// `false` quando a fila terminou.
    pub fn proxima(&mut self, sozinha: bool) -> bool {
        let Some(p) = self.atual else {
            return false;
        };
        if sozinha && self.repetir == Repetir::Uma {
            return true;
        }
        if p + 1 < self.ordem.len() {
            self.atual = Some(p + 1);
        } else if self.repetir == Repetir::Nada {
            return false;
        } else {
            if self.aleatoria {
                self.embaralhar(None);
            }
            self.atual = Some(0);
        }
        true
    }

    pub fn anterior(&mut self) -> bool {
        match self.atual {
            Some(p) if p > 0 => self.atual = Some(p - 1),
            Some(_) if self.repetir != Repetir::Nada => self.atual = Some(self.ordem.len() - 1),
            _ => return false,
        }
        true
    }

    /// Liga ou desliga sem trocar o que está tocando.
    pub fn por_aleatoria(&mut self, sim: bool) {
        if sim == self.aleatoria {
            return;
        }
        let i = self.indice();
        self.aleatoria = sim;
        if sim {
            self.embaralhar(i);
            self.atual = i.map(|_| 0);
        } else {
            self.ordem = (0..self.itens.len()).collect();
            self.atual = i;
        }
    }

    fn embaralhar(&mut self, primeiro: Option<usize>) {
        self.ordem = (0..self.itens.len()).collect();
        for i in (1..self.ordem.len()).rev() {
            let j = (self.sortear() % (i as u64 + 1)) as usize;
            self.ordem.swap(i, j);
        }
        if let Some(p) = primeiro.and_then(|f| self.ordem.iter().position(|&x| x == f)) {
            self.ordem.swap(0, p);
        }
    }

    /// xorshift64: basta para embaralhar músicas.
    fn sortear(&mut self) -> u64 {
        self.semente ^= self.semente << 13;
        self.semente ^= self.semente >> 7;
        self.semente ^= self.semente << 17;
        self.semente
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn fila(n: usize) -> Fila<usize> {
        let mut f = Fila::nova(7);
        f.trocar((0..n).collect(), None);
        f
    }

    #[test]
    fn segue_e_termina() {
        let mut f = fila(3);
        assert_eq!(f.atual(), Some(&0));
        assert!(!f.anterior());
        assert!(f.proxima(true) && f.proxima(true) && !f.proxima(true));
        assert_eq!(f.atual(), Some(&2));
        f.repetir = Repetir::Tudo;
        assert!(f.proxima(true));
        assert_eq!(f.atual(), Some(&0));
        assert!(f.anterior());
        assert_eq!(f.atual(), Some(&2));
    }

    #[test]
    fn repetir_uma_so_vale_sozinha() {
        let mut f = fila(3);
        f.repetir = Repetir::Uma;
        assert!(f.proxima(true));
        assert_eq!(f.atual(), Some(&0));
        assert!(f.proxima(false));
        assert_eq!(f.atual(), Some(&1));
    }

    #[test]
    fn aleatoria_passa_uma_vez_por_todas() {
        let mut f = fila(50);
        f.ir_para(20);
        f.por_aleatoria(true);
        assert_eq!(f.atual(), Some(&20));
        let mut vistas = vec![20];
        while f.proxima(true) {
            vistas.push(*f.atual().unwrap());
        }
        assert_ne!(vistas[1..4], [21, 22, 23]);
        vistas.sort_unstable();
        assert_eq!(vistas, (0..50).collect::<Vec<_>>());
        let i = *f.atual().unwrap();
        f.por_aleatoria(false);
        assert_eq!((f.atual(), f.indice()), (Some(&i), Some(i)));
    }

    #[test]
    fn mexer_nao_troca_o_que_toca() {
        for aleatoria in [false, true] {
            let mut f = fila(5);
            f.ir_para(2);
            f.por_aleatoria(aleatoria);
            f.mover(0, 4);
            assert_eq!(f.itens(), [1, 2, 3, 4, 0]);
            assert_eq!(f.atual(), Some(&2));
            f.em_seguida(vec![10, 11]);
            assert_eq!(f.atual(), Some(&2));
            f.proxima(false);
            assert_eq!(f.atual(), Some(&10));
            assert!(!f.tirar(0));
            assert_eq!(f.atual(), Some(&10));
            assert!(f.tirar(f.indice().unwrap()));
            assert_eq!(f.atual(), Some(&11));
        }
    }

    #[test]
    fn vazia() {
        let mut f = fila(1);
        assert!(f.tirar(0));
        assert_eq!(f.atual(), None);
        assert!(!f.proxima(true) && !f.anterior() && !f.tirar(3));
        f.somar(vec![4]);
        assert_eq!(f.atual(), Some(&4));
    }
}
