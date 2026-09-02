//! La minute écoulée pour un seul modèle : ses deux files et le calcul
//! d'attente qui s'en déduit.

use super::FENETRE_QUOTA;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// La minute écoulée pour un modèle.
#[derive(Default)]
pub struct FenetreModele {
    /// Requêtes parties mais pas encore comptées : instant, jetons estimés,
    /// identifiant de réservation.
    ///
    /// Sans elles, deux requêtes concurrentes voient la même place libre et
    /// partent ensemble. La place est donc prise à l'envoi sur une estimation.
    reserves: VecDeque<(Instant, u32, u64)>,
    /// Ce qu'Albert a compté dans la minute : instant, jetons d'entrée. Les
    /// requêtes refusées y figurent aussi, un 429 coûtant son volume.
    comptes: VecDeque<(Instant, u32)>,
}

impl FenetreModele {
    /// Retire les entrées sorties de la fenêtre d'une minute.
    ///
    /// Balayage complet plutôt que retrait en tête : `confirmer` réinsère une
    /// entrée à son instant de départ, l'ordre d'arrivée n'est donc pas
    /// forcément chronologique.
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
    }

    /// Note des jetons comptés par Albert hors de toute réservation.
    pub fn compte(&mut self, jetons: u32, maintenant: Instant) {
        self.purger(maintenant);
        self.comptes.push_back((maintenant, jetons));
    }

    /// Remplace l'estimation d'une réservation par le compte réel, en gardant
    /// son instant de départ : c'est lui qui date la place dans la fenêtre.
    ///
    /// Sans réservation correspondante, il n'y a rien à corriger : la place est
    /// sortie par la purge, donc la requête a plus d'une minute et Albert ne la
    /// compte plus non plus.
    pub fn confirmer(&mut self, id: u64, jetons_reels: u32) {
        let maintenant = Instant::now();
        self.purger(maintenant);
        let Some(position) = self.reserves.iter().position(|(_, _, r)| *r == id) else {
            return;
        };
        if let Some((depart, _, _)) = self.reserves.remove(position) {
            self.comptes.push_back((depart, jetons_reels));
        }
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

    /// Départ de l'entrée la plus ancienne encore dans la minute. C'est elle
    /// qui rendra sa place en premier.
    pub fn plus_ancien(&self) -> Option<Instant> {
        self.comptes
            .iter()
            .map(|(instant, _)| *instant)
            .chain(self.reserves.iter().map(|(instant, _, _)| *instant))
            .min()
    }

    /// Temps à attendre pour que la fenêtre repasse sous `limite` jetons
    /// d'entrée. `None` s'il reste de la place.
    ///
    /// Les entrées sont triées par ancienneté : les retirer par la tête simule
    /// l'écoulement de la fenêtre. Les requêtes en vol comptent au même titre
    /// que les appels aboutis, sur une estimation que le retour d'Albert
    /// corrige.
    pub fn attente_jetons(
        &mut self,
        limite: u64,
        maintenant: Instant,
        exclure: Option<u64>,
    ) -> Option<Duration> {
        self.purger(maintenant);

        // Les deux files fusionnées par ancienneté : c'est l'ordre dans lequel
        // la place se libère et donc celui du calcul d'attente.
        let mut fenetre: Vec<(Instant, u64)> = self
            .comptes
            .iter()
            .map(|(instant, jetons)| (*instant, *jetons as u64))
            .chain(
                self.reserves
                    .iter()
                    .filter(|(_, _, reserve)| Some(*reserve) != exclure)
                    .map(|(instant, jetons, _)| (*instant, *jetons as u64)),
            )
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
    /// Même calcul que pour les jetons, chaque entrée comptant pour une. Les
    /// requêtes en vol comptent aussi : leur réservation vaut occupation.
    pub fn attente_requetes(
        &mut self,
        limite: u64,
        maintenant: Instant,
        exclure: Option<u64>,
    ) -> Option<Duration> {
        self.purger(maintenant);

        let mut instants: Vec<Instant> = self
            .comptes
            .iter()
            .map(|(instant, _)| *instant)
            .chain(
                self.reserves
                    .iter()
                    .filter(|(_, _, reserve)| Some(*reserve) != exclure)
                    .map(|(instant, _, _)| *instant),
            )
            .collect();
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
