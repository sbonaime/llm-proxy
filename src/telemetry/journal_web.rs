//! # Tampon des dernières lignes de journal, pour la page `/log`
//!
//! `journalctl` fait mieux sous systemd, mais la tâche planifiée Windows
//! n'écrit sa sortie nulle part de consultable. D'où ce tampon en mémoire.
//!
//! Deux bornes. [`LIGNES_GARDEES`] et [`LONGUEUR_MAX`] pour la mémoire, le
//! service tournant sous `MemoryMax=200M`. Et le filtre `info` posé sur la
//! couche (voir `telemetry::initialiser`) pour le contenu : au-delà, le proxy
//! journalise les requêtes et les réponses brutes, qui n'ont rien à faire sur
//! une route HTTP.

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

/// Lignes conservées, soit une trentaine de kilo-octets.
const LIGNES_GARDEES: usize = 300;

/// Au-delà, la ligne est coupée : une seule ligne monstrueuse ne doit pas
/// chasser les 299 autres.
const LONGUEUR_MAX: usize = 1000;

/// Marque une ligne coupée, pour que la page ne laisse pas croire à un message
/// complet.
const COUPURE: &str = " [...]";

/// Une ligne de journal et son rang, qui permet à la page de ne demander que
/// la suite au lieu de tout réafficher.
#[derive(Clone, serde::Serialize)]
pub struct Ligne {
    pub rang: u64,
    pub texte: String,
}

/// Le tampon lui-même.
pub struct JournalWeb {
    etat: Mutex<Etat>,
}

struct Etat {
    lignes: VecDeque<Ligne>,
    /// Fin de ligne pas encore terminée par un `\n`. La couche `fmt` écrit
    /// normalement une ligne entière d'un coup, mais rien ne le garantit.
    partiel: String,
    prochain_rang: u64,
}

impl JournalWeb {
    fn new() -> Self {
        JournalWeb {
            etat: Mutex::new(Etat {
                lignes: VecDeque::with_capacity(LIGNES_GARDEES),
                partiel: String::new(),
                prochain_rang: 1,
            }),
        }
    }

    /// Ajoute ce qui vient d'être écrit, en ne retenant que les lignes
    /// complètes.
    fn ecrire(&self, donnees: &str) {
        let Ok(mut etat) = self.etat.lock() else {
            return; // Un verrou empoisonné ne doit pas faire paniquer un log.
        };

        etat.partiel.push_str(donnees);
        while let Some(fin) = etat.partiel.find('\n') {
            let ligne: String = etat.partiel.drain(..=fin).collect();
            let ligne = ligne.trim_end().to_string();
            if ligne.is_empty() {
                continue;
            }
            etat.pousser(ligne);
        }
    }

    /// Les lignes de rang strictement supérieur à `apres`, ou toutes si `None`.
    ///
    /// Un rang plus grand que tout le tampon vient d'un onglet ouvert avant un
    /// redémarrage : on rend tout, sinon la page ne recevrait plus rien.
    pub fn depuis(&self, apres: Option<u64>) -> Vec<Ligne> {
        let Ok(etat) = self.etat.lock() else {
            return Vec::new();
        };

        let dernier = etat.lignes.back().map(|l| l.rang).unwrap_or(0);
        match apres {
            Some(rang) if rang <= dernier => etat
                .lignes
                .iter()
                .filter(|l| l.rang > rang)
                .cloned()
                .collect(),
            _ => etat.lignes.iter().cloned().collect(),
        }
    }
}

impl Etat {
    fn pousser(&mut self, mut texte: String) {
        if texte.chars().count() > LONGUEUR_MAX {
            texte = texte.chars().take(LONGUEUR_MAX).collect::<String>() + COUPURE;
        }

        self.lignes.push_back(Ligne {
            rang: self.prochain_rang,
            texte,
        });
        self.prochain_rang += 1;

        while self.lignes.len() > LIGNES_GARDEES {
            self.lignes.pop_front();
        }
    }
}

/// Le tampon du processus.
pub fn journal() -> &'static JournalWeb {
    static JOURNAL: OnceLock<JournalWeb> = OnceLock::new();
    JOURNAL.get_or_init(JournalWeb::new)
}

/// Destination d'écriture de la couche `fmt` qui alimente le tampon.
#[derive(Clone, Copy, Default)]
pub struct EcrivainJournal;

impl std::io::Write for EcrivainJournal {
    fn write(&mut self, donnees: &[u8]) -> std::io::Result<usize> {
        journal().ecrire(&String::from_utf8_lossy(donnees));
        Ok(donnees.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for EcrivainJournal {
    type Writer = EcrivainJournal;

    fn make_writer(&'a self) -> Self::Writer {
        *self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le tampon du processus est partagé par tous les tests : chacun travaille
    /// sur le sien.
    fn tampon() -> JournalWeb {
        JournalWeb::new()
    }

    #[test]
    fn seules_les_lignes_terminees_sont_retenues() {
        let journal = tampon();
        journal.ecrire("première ligne\ndébut de la ");
        assert_eq!(journal.depuis(None).len(), 1);

        journal.ecrire("seconde\n");
        let lignes = journal.depuis(None);
        assert_eq!(lignes.len(), 2);
        assert_eq!(lignes[1].texte, "début de la seconde");
    }

    #[test]
    fn plusieurs_lignes_d_une_seule_ecriture_sont_separees() {
        let journal = tampon();
        journal.ecrire("une\ndeux\ntrois\n");
        assert_eq!(journal.depuis(None).len(), 3);
    }

    #[test]
    fn le_tampon_ne_grandit_pas_indefiniment() {
        let journal = tampon();
        for i in 0..(LIGNES_GARDEES + 50) {
            journal.ecrire(&format!("ligne {}\n", i));
        }

        let lignes = journal.depuis(None);
        assert_eq!(lignes.len(), LIGNES_GARDEES);
        // Les plus anciennes sont parties, les rangs ne sont pas réattribués.
        assert_eq!(lignes[0].texte, "ligne 50");
        assert_eq!(lignes[0].rang, 51);
    }

    #[test]
    fn une_ligne_monstrueuse_est_coupee() {
        let journal = tampon();
        journal.ecrire(&("a".repeat(LONGUEUR_MAX * 3) + "\n"));

        let texte = &journal.depuis(None)[0].texte;
        assert_eq!(
            texte.chars().count(),
            LONGUEUR_MAX + COUPURE.chars().count()
        );
        assert!(texte.ends_with(COUPURE));
    }

    #[test]
    fn la_page_ne_redemande_que_la_suite() {
        let journal = tampon();
        journal.ecrire("une\ndeux\n");
        let vues = journal.depuis(None);
        let dernier = vues.last().expect("deux lignes écrites").rang;

        assert!(journal.depuis(Some(dernier)).is_empty());

        journal.ecrire("trois\n");
        let suite = journal.depuis(Some(dernier));
        assert_eq!(suite.len(), 1);
        assert_eq!(suite[0].texte, "trois");
    }

    /// Un onglet resté ouvert pendant un redémarrage du proxy demande la suite
    /// d'un rang que le nouveau tampon n'a jamais atteint : il doit repartir du
    /// tampon entier plutôt que de rester vide indéfiniment.
    #[test]
    fn un_rang_venu_d_avant_un_redemarrage_rend_tout_le_tampon() {
        let journal = tampon();
        journal.ecrire("après redémarrage\n");
        assert_eq!(journal.depuis(Some(9_000)).len(), 1);
    }
}
