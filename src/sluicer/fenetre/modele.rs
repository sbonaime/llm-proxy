//! La minute écoulée pour un seul modèle : ses deux files et le calcul
//! d'attente qui s'en déduit.

use super::FENETRE_QUOTA;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// La minute écoulée pour un modèle.
#[derive(Default)]
pub struct FenetreModele {
    /// Requêtes en cours : départ, jetons estimés, identifiant. La page les
    /// montre ; Albert les ignore jusqu'à leur fin, le calcul d'attente aussi.
    reserves: VecDeque<(Instant, u32, u64)>,
    /// Ce qu'Albert a compté dans la minute : instant de fin, jetons.
    comptes: VecDeque<(Instant, u32)>,
    /// Allures à l'instant `allure_a`, en jetons et en requêtes : ce que
    /// montrent les deux barres de la page d'état.
    allure: f64,
    allure_requetes: f64,
    allure_a: Option<Instant>,
}

/// Ce qui reste d'un départ après `age` : la moitié à 42 secondes.
fn oubli(age: Duration) -> f64 {
    (-age.as_secs_f64() / FENETRE_QUOTA.as_secs_f64()).exp()
}

impl FenetreModele {
    /// Allures à `maintenant`, jetons puis requêtes par minute.
    pub fn allures(&self, maintenant: Instant) -> (u64, u64) {
        let reste = self.reste_a(maintenant);
        (
            (self.allure * reste).round() as u64,
            (self.allure_requetes * reste).round() as u64,
        )
    }

    /// Part des allures qui reste depuis leur dernière mise à jour.
    fn reste_a(&self, maintenant: Instant) -> f64 {
        oubli(
            self.allure_a
                .map_or(Duration::ZERO, |a| maintenant.saturating_duration_since(a)),
        )
    }

    /// Ajoute un départ vieux de `age`. Des jetons négatifs corrigent une
    /// estimation, sans compter de requête.
    fn peser(&mut self, jetons: f64, requetes: f64, age: Duration, maintenant: Instant) {
        let (reste, poids) = (self.reste_a(maintenant), oubli(age));
        self.allure = (self.allure * reste + jetons * poids).max(0.0);
        self.allure_requetes = self.allure_requetes * reste + requetes * poids;
        self.allure_a = Some(maintenant);
    }

    /// Retire les entrées sorties de la minute. Balayage complet et non retrait
    /// en tête : `confirmer` réinsère une entrée à son instant de départ.
    pub fn purger(&mut self, maintenant: Instant) {
        self.reserves
            .retain(|(instant, _, _)| maintenant.duration_since(*instant) < FENETRE_QUOTA);
        self.comptes
            .retain(|(instant, _)| maintenant.duration_since(*instant) < FENETRE_QUOTA);
    }

    /// Prend la place d'une requête qui part, sur une estimation.
    pub fn reserver(&mut self, jetons: u32, id: u64, maintenant: Instant) {
        self.purger(maintenant);
        self.reserves.push_back((maintenant, jetons, id));
        self.peser(jetons as f64, 1.0, Duration::ZERO, maintenant);
    }

    /// Note des jetons comptés par Albert hors de toute réservation.
    pub fn compte(&mut self, jetons: u32, maintenant: Instant) {
        self.purger(maintenant);
        self.comptes.push_back((maintenant, jetons));
        self.peser(jetons as f64, 1.0, Duration::ZERO, maintenant);
    }

    /// Compte une requête terminée, datée de sa fin : Albert la compte à ce
    /// moment-là (mesuré le 3 novembre 2026).
    pub fn confirmer(&mut self, id: u64, jetons_reels: u32) {
        let maintenant = Instant::now();
        self.purger(maintenant);
        self.comptes.push_back((maintenant, jetons_reels));
        let Some(position) = self.reserves.iter().position(|(_, _, r)| *r == id) else {
            return;
        };
        if let Some((depart, estimes, _)) = self.reserves.remove(position) {
            self.peser(
                jetons_reels as f64 - estimes as f64,
                0.0,
                maintenant.saturating_duration_since(depart),
                maintenant,
            );
        }
    }

    /// Les entrées de la minute, âge en millisecondes et jetons, pour l'écrire
    /// sur disque. Les requêtes en cours y entrent à leur estimation : coupées
    /// par l'arrêt, elles peuvent encore être comptées par Albert.
    pub fn exporter(&self, maintenant: Instant) -> Vec<(u64, u32)> {
        self.comptes
            .iter()
            .map(|(instant, jetons)| (*instant, *jetons))
            .chain(
                self.reserves
                    .iter()
                    .map(|(instant, jetons, _)| (*instant, *jetons)),
            )
            .map(|(instant, jetons)| {
                (
                    maintenant.duration_since(instant).as_millis() as u64,
                    jetons,
                )
            })
            .collect()
    }

    /// Repose une entrée à son âge d'origine, écoulement du disque compris.
    /// Une entrée sortie de la minute est sautée. De même quand l'horloge ne
    /// remonte pas si loin : sous Windows, juste après un redémarrage.
    pub fn importer(&mut self, age: Duration, jetons: u32, maintenant: Instant) {
        if age >= FENETRE_QUOTA {
            return;
        }
        let Some(depart) = maintenant.checked_sub(age) else {
            return;
        };
        self.comptes.push_back((depart, jetons));
        self.peser(jetons as f64, 1.0, age, maintenant);
    }

    /// Jetons comptés par Albert dans la minute, réservations exclues.
    pub fn total_compte(&self) -> u64 {
        self.comptes.iter().map(|(_, jetons)| *jetons as u64).sum()
    }

    /// Ce que la minute porte, jetons puis requêtes, réservations comprises :
    /// c'est le poids que voit le calcul d'attente.
    pub fn charge(&self) -> (u64, u64) {
        let jetons = self.total_compte()
            + self
                .reserves
                .iter()
                .map(|(_, jetons, _)| *jetons as u64)
                .sum::<u64>();
        (jetons, (self.comptes.len() + self.reserves.len()) as u64)
    }

    /// L'entrée la plus ancienne, avec ses jetons : c'est elle qui rendra sa
    /// place en premier et la page dit combien.
    pub fn plus_ancienne_entree(&self) -> Option<(Instant, u64)> {
        self.comptes
            .iter()
            .map(|(instant, jetons)| (*instant, *jetons as u64))
            .chain(
                self.reserves
                    .iter()
                    .map(|(instant, jetons, _)| (*instant, *jetons as u64)),
            )
            .min_by_key(|(instant, _)| *instant)
    }

    /// Temps à attendre pour repasser sous `limite` jetons, `None` s'il reste
    /// de la place. Retirer les entrées par la tête simule l'écoulement. Les
    /// requêtes en cours ne comptent pas : Albert ne les voit pas à l'entrée.
    pub fn attente_jetons(&mut self, limite: u64, maintenant: Instant) -> Option<Duration> {
        self.purger(maintenant);

        // Rangées par ancienneté : c'est l'ordre dans lequel la place se libère.
        let mut fenetre: Vec<(Instant, u64)> = self
            .comptes
            .iter()
            .map(|(instant, jetons)| (*instant, *jetons as u64))
            .collect();
        fenetre.sort_by_key(|(instant, _)| *instant);

        let mut total: u64 = fenetre.iter().map(|(_, jetons)| jetons).sum();
        if total < limite {
            return None;
        }

        for (instant, jetons) in fenetre.iter() {
            total -= jetons;
            if total < limite {
                return Some(FENETRE_QUOTA - maintenant.duration_since(*instant));
            }
        }
        Some(FENETRE_QUOTA)
    }

    /// Temps à attendre pour que la fenêtre repasse sous `limite` requêtes.
    ///
    /// Même calcul que pour les jetons, chaque requête terminée comptant pour
    /// une.
    pub fn attente_requetes(&mut self, limite: u64, maintenant: Instant) -> Option<Duration> {
        self.purger(maintenant);

        let mut instants: Vec<Instant> = self.comptes.iter().map(|(instant, _)| *instant).collect();
        instants.sort_unstable();

        let mut total = instants.len() as u64;
        if total < limite {
            return None;
        }

        for instant in instants.iter() {
            total -= 1;
            if total < limite {
                return Some(FENETRE_QUOTA - maintenant.duration_since(*instant));
            }
        }
        Some(FENETRE_QUOTA)
    }
}
