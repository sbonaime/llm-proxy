//! # Fenêtre glissante d'une minute, modèle par modèle
//!
//! Deux files par modèle : les requêtes parties dont la réponse n'est pas
//! encore connue et ce qu'Albert a compté. Les deux pèsent sur le quota, la
//! première parce qu'Albert compte les jetons à l'admission, pas quand il
//! répond.
//!
//! Rien ne sort de ces files avant la minute. Une requête refusée par un 429 a
//! coûté son volume malgré tout (mesure du 2026-08-29) et une requête perdue
//! en route a pu arriver chez Albert : les deux restent comptées.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Largeur de la fenêtre glissante, calée sur celle des quotas d'Albert.
pub(crate) const FENETRE_QUOTA: Duration = Duration::from_secs(60);

/// Compteur des identifiants de réservation, unique au processus.
static PROCHAINE_RESERVATION: AtomicU64 = AtomicU64::new(0);

/// Les fenêtres de quota, une par nom canonique de modèle.
#[derive(Clone, Default)]
pub(super) struct Fenetres {
    modeles: Arc<Mutex<HashMap<String, FenetreModele>>>,
}

impl Fenetres {
    /// Temps à attendre avant d'appeler `modele` pour rester sous `limite`
    /// jetons d'entrée par minute. `None` s'il reste de la place.
    ///
    /// `exclure` écarte une réservation du calcul : celle de la requête pour
    /// qui on calcule, quand elle est déjà posée.
    pub(super) fn attente_jetons(
        &self,
        modele: &str,
        limite: u64,
        exclure: Option<u64>,
    ) -> Option<Duration> {
        let mut modeles = self.modeles.lock().ok()?;
        modeles
            .get_mut(modele)?
            .attente_jetons(limite, Instant::now(), exclure)
    }

    /// Même calcul pour les requêtes par minute, chaque entrée comptant pour
    /// une.
    pub(super) fn attente_requetes(
        &self,
        modele: &str,
        limite: u64,
        exclure: Option<u64>,
    ) -> Option<Duration> {
        let mut modeles = self.modeles.lock().ok()?;
        modeles
            .get_mut(modele)?
            .attente_requetes(limite, Instant::now(), exclure)
    }

    /// Prend la place d'une requête qui part, sur une estimation en jetons.
    ///
    /// La place n'est jamais rendue : elle sort de la fenêtre par la purge, une
    /// minute plus tard. Le jeton rendu ne sert qu'à la confirmer.
    pub(super) fn reserver(
        &self,
        modele: &str,
        jetons_predits: u32,
        octets: usize,
        cle: u64,
    ) -> Reservation {
        let id = PROCHAINE_RESERVATION.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut modeles) = self.modeles.lock() {
            modeles.entry(modele.to_string()).or_default().reserver(
                jetons_predits,
                id,
                Instant::now(),
            );
        }
        Reservation {
            modele: modele.to_string(),
            id,
            jetons: jetons_predits,
            octets,
            cle,
        }
    }

    /// Prend la place sous le même verrou que le calcul d'attente.
    ///
    /// Calculer puis réserver en deux prises de verrou laisse tous les
    /// attendants d'une fenêtre pleine viser le même instant de libération :
    /// ils se réveillent ensemble, prennent la même place et Albert refuse le
    /// surnombre. En cas d'échec, les deux attentes sont rendues séparément
    /// pour que le journal nomme celle qui commande.
    ///
    /// Un plafond à `None` ne contraint pas : plafond inconnu pour les
    /// requêtes, requête plus grosse que le plafond pour les jetons.
    pub(super) fn tenter(
        &self,
        modele: &str,
        plafond_requetes: Option<u64>,
        plafond_jetons: Option<u64>,
        jetons_predits: u32,
        octets: usize,
        cle: u64,
    ) -> Result<Reservation, (Option<Duration>, Option<Duration>)> {
        let id = PROCHAINE_RESERVATION.fetch_add(1, Ordering::Relaxed);
        let place = || Reservation {
            modele: modele.to_string(),
            id,
            jetons: jetons_predits,
            octets,
            cle,
        };

        // Verrou empoisonné : la place part sans être enregistrée, comme dans
        // `reserver`. Rendre une attente ferait tourner l'appelant sans fin.
        let Ok(mut modeles) = self.modeles.lock() else {
            return Ok(place());
        };

        // Un seul instant pour la purge et les deux calculs : deux appels à
        // `Instant::now()` dateraient différemment la même tentative.
        let maintenant = Instant::now();
        let (requetes, jetons) = match modeles.get_mut(modele) {
            Some(fenetre) => (
                plafond_requetes
                    .and_then(|limite| fenetre.attente_requetes(limite, maintenant, None)),
                plafond_jetons.and_then(|limite| fenetre.attente_jetons(limite, maintenant, None)),
            ),
            // Modèle jamais appelé : la fenêtre est vide, rien ne retient.
            None => (None, None),
        };

        if requetes.is_some() || jetons.is_some() {
            return Err((requetes, jetons));
        }

        modeles
            .entry(modele.to_string())
            .or_default()
            .reserver(jetons_predits, id, maintenant);
        Ok(place())
    }

    /// Ce que chaque fenêtre vivante porte : jetons et requêtes de la minute,
    /// réservations comprises. Trié par jetons décroissants.
    pub(super) fn instantane(&self) -> Vec<(String, u64, u64)> {
        let Ok(mut modeles) = self.modeles.lock() else {
            return Vec::new();
        };
        let maintenant = Instant::now();
        let mut vues: Vec<(String, u64, u64)> = modeles
            .iter_mut()
            .filter_map(|(nom, fenetre)| {
                fenetre.purger(maintenant);
                let (jetons, requetes) = fenetre.charge();
                (requetes > 0).then(|| (nom.clone(), jetons, requetes))
            })
            .collect();
        vues.sort_by_key(|(_, jetons, _)| std::cmp::Reverse(*jetons));
        vues
    }

    /// Jetons portés par la minute, réservations comprises et départ de la
    /// plus ancienne entrée. Sert au lissage, qui raisonne sur ce qu'il reste
    /// de budget et sur la place qui se libérera en premier.
    pub(super) fn charge(&self, modele: &str) -> (u64, Option<Instant>) {
        let Ok(mut modeles) = self.modeles.lock() else {
            return (0, None);
        };
        let Some(fenetre) = modeles.get_mut(modele) else {
            return (0, None);
        };
        fenetre.purger(Instant::now());
        (fenetre.charge().0, fenetre.plus_ancien())
    }

    /// Note des jetons comptés par Albert sans réservation à confirmer.
    pub(super) fn compte(&self, modele: &str, jetons: u32) {
        if let Ok(mut modeles) = self.modeles.lock() {
            modeles
                .entry(modele.to_string())
                .or_default()
                .compte(jetons, Instant::now());
        }
    }

    /// Note des jetons comptés à un instant donné, pour les tests de fenêtre.
    #[cfg(test)]
    pub(super) fn compte_a(&self, modele: &str, jetons: u32, instant: Instant) {
        if let Ok(mut modeles) = self.modeles.lock() {
            modeles
                .entry(modele.to_string())
                .or_default()
                .compte(jetons, instant);
        }
    }

    /// Déplace une réservation vers les comptes réels et rend le total de la
    /// minute, dont Albert vient de prouver qu'il l'accepte.
    pub(super) fn confirmer(&self, modele: &str, id: u64, jetons_reels: u32) -> u64 {
        let Ok(mut modeles) = self.modeles.lock() else {
            return 0;
        };
        let fenetre = modeles.entry(modele.to_string()).or_default();
        fenetre.confirmer(id, jetons_reels);
        fenetre.total_compte()
    }
}

/// La minute écoulée pour un modèle.
#[derive(Default)]
pub(super) struct FenetreModele {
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
    fn purger(&mut self, maintenant: Instant) {
        self.reserves
            .retain(|(instant, _, _)| maintenant.duration_since(*instant) < FENETRE_QUOTA);
        self.comptes
            .retain(|(instant, _)| maintenant.duration_since(*instant) < FENETRE_QUOTA);
    }

    /// Prend la place d'une requête qui part, sur une estimation.
    pub(super) fn reserver(&mut self, jetons: u32, id: u64, maintenant: Instant) {
        self.purger(maintenant);
        self.reserves.push_back((maintenant, jetons, id));
    }

    /// Note des jetons comptés par Albert hors de toute réservation.
    pub(super) fn compte(&mut self, jetons: u32, maintenant: Instant) {
        self.purger(maintenant);
        self.comptes.push_back((maintenant, jetons));
    }

    /// Remplace l'estimation d'une réservation par le compte réel, en gardant
    /// son instant de départ : c'est lui qui date la place dans la fenêtre.
    ///
    /// Sans réservation correspondante, il n'y a rien à corriger : la place est
    /// sortie par la purge, donc la requête a plus d'une minute et Albert ne la
    /// compte plus non plus.
    pub(super) fn confirmer(&mut self, id: u64, jetons_reels: u32) {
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
    pub(super) fn total_compte(&self) -> u64 {
        self.comptes.iter().map(|(_, jetons)| *jetons as u64).sum()
    }

    /// Ce que la minute porte, jetons puis requêtes, réservations comprises :
    /// c'est le poids que voit le calcul d'attente.
    pub(super) fn charge(&self) -> (u64, u64) {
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
    pub(super) fn plus_ancien(&self) -> Option<Instant> {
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
    /// l'écoulement de la fenêtre.
    ///
    /// Les requêtes en vol comptent au même titre que les appels aboutis :
    /// c'est ce qui empêche deux appels simultanés de voir la même place.
    ///
    /// Limite connue : l'estimation d'une requête en vol vaut la taille de son
    /// corps divisée par quatre, la tokenisation réelle n'étant connue qu'au
    /// retour d'Albert. Un écart d'estimation se corrige à la libération.
    pub(super) fn attente_jetons(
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
    pub(super) fn attente_requetes(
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

/// Place prise dans la fenêtre d'un modèle, à confirmer quand Albert a répondu.
///
/// Simple jeton : la lâcher ne rend rien. La place sort de la fenêtre une
/// minute après le départ de la requête, qu'elle ait abouti, échoué ou été
/// refusée. Elle voyage jusqu'à la lecture de `usage.prompt_tokens`, seul
/// endroit où l'estimation peut être remplacée par le compte réel.
pub struct Reservation {
    modele: String,
    id: u64,
    /// Jetons prédits à l'envoi, ceux que porte l'entrée de la fenêtre.
    jetons: u32,
    /// Taille du corps envoyé et conversation dont il est un tour : de quoi
    /// apprendre la prédiction quand Albert aura rendu son compte.
    octets: usize,
    cle: u64,
}

impl Reservation {
    pub(super) fn modele(&self) -> &str {
        &self.modele
    }

    pub(super) fn id(&self) -> u64 {
        self.id
    }

    pub(super) fn jetons(&self) -> u32 {
        self.jetons
    }

    pub(super) fn octets(&self) -> usize {
        self.octets
    }

    pub(super) fn cle(&self) -> u64 {
        self.cle
    }
}
