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

mod modele;
pub(super) use modele::FenetreModele;

use std::collections::HashMap;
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
