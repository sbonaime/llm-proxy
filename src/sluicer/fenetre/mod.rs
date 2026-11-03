//! # Fenêtre glissante d'une minute, modèle par modèle
//!
//! Deux files par modèle : les requêtes parties dont la réponse n'est pas
//! encore connue et ce qu'Albert a compté. Les deux pèsent sur le quota, la
//! première parce qu'Albert compte les jetons à l'admission, pas quand il
//! répond.
//!
//! Rien ne sort de ces files avant la minute. Une requête refusée par un 429
//! garde sa place, redatée au renvoi de sa reprise. Une requête perdue en
//! route a pu arriver chez Albert : elle reste comptée.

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

/// Ce qu'une fenêtre vivante porte, pour la page d'état. Sérialisée telle
/// quelle dans `/status`, d'où les noms de champs qui y paraissent.
#[derive(serde::Serialize)]
pub(crate) struct ChargeFenetre {
    pub modele: String,
    #[serde(rename = "jetons_minute")]
    pub jetons: u64,
    #[serde(rename = "requetes_minute")]
    pub requetes: u64,
    /// Quand la plus ancienne entrée sort de la minute et ce qu'elle rend. Une
    /// fenêtre vivante en a toujours une, sinon elle n'est pas dans la liste.
    pub liberation_secs: u64,
    pub jetons_liberes: u64,
}

/// Les allures d'un modèle, jetons et requêtes par minute : elles montent à
/// chaque départ, redescendent ensuite.
#[derive(serde::Serialize)]
pub(crate) struct AllureModele {
    pub modele: String,
    pub allure_minute: u64,
    pub allure_requetes: u64,
}

/// Seuil sous lequel l'allure en jetons ne se lit plus.
const ALLURE_NEGLIGEABLE: u64 = 500;

/// Les fenêtres de quota, une par nom canonique de modèle.
#[derive(Clone, Default)]
pub(super) struct Fenetres {
    modeles: Arc<Mutex<HashMap<String, FenetreModele>>>,
}

impl Fenetres {
    /// Temps à attendre avant d'appeler `modele` pour rester sous `limite`
    /// jetons d'entrée par minute, `None` s'il reste de la place. `exclure`
    /// écarte la réservation de la requête pour qui on calcule.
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
    /// Elle n'est jamais rendue, la purge l'évacue une minute plus tard.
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
            attente: Duration::ZERO,
        }
    }

    /// Prend la place sous le même verrou que le calcul d'attente : en deux
    /// prises, tous les attendants se réveillent ensemble sur la même place et
    /// Albert refuse le surnombre. Un plafond à `None` ne contraint pas.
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
            attente: Duration::ZERO,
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
    pub(super) fn instantane(&self) -> Vec<ChargeFenetre> {
        let Ok(mut modeles) = self.modeles.lock() else {
            return Vec::new();
        };
        let maintenant = Instant::now();
        let mut vues: Vec<ChargeFenetre> = modeles
            .iter_mut()
            .filter_map(|(nom, fenetre)| {
                fenetre.purger(maintenant);
                let (jetons, requetes) = fenetre.charge();
                /* Pas d'entrée, pas de fenêtre : le `?` remplace le test sur
                les requêtes, les deux disent la même chose. */
                let (depart, jetons_liberes) = fenetre.plus_ancienne_entree()?;
                Some(ChargeFenetre {
                    modele: nom.clone(),
                    jetons,
                    requetes,
                    liberation_secs: FENETRE_QUOTA
                        .saturating_sub(maintenant.saturating_duration_since(depart))
                        .as_secs(),
                    jetons_liberes,
                })
            })
            .collect();
        vues.sort_by_key(|vue| std::cmp::Reverse(vue.jetons));
        vues
    }

    /// L'allure de chaque modèle tant qu'elle se lit. Elle survit à la
    /// fenêtre : la barre descend encore quand plus rien n'y figure.
    pub(super) fn allures(&self) -> Vec<AllureModele> {
        let Ok(modeles) = self.modeles.lock() else {
            return Vec::new();
        };
        let maintenant = Instant::now();
        modeles
            .iter()
            .map(|(nom, fenetre)| {
                let (allure_minute, allure_requetes) = fenetre.allures(maintenant);
                AllureModele {
                    modele: nom.clone(),
                    allure_minute,
                    allure_requetes,
                }
            })
            .filter(|a| a.allure_minute >= ALLURE_NEGLIGEABLE || a.allure_requetes > 0)
            .collect()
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
        (
            fenetre.charge().0,
            fenetre.plus_ancienne_entree().map(|(instant, _)| instant),
        )
    }

    /// Redate la place d'une requête qui repart après un 429.
    pub(super) fn redater(&self, modele: &str, id: u64, jetons: u32) {
        if let Ok(mut modeles) = self.modeles.lock() {
            modeles
                .entry(modele.to_string())
                .or_default()
                .redater(id, jetons, Instant::now());
        }
    }

    /// Note des jetons comptés par Albert sans réservation à confirmer.
    pub(super) fn compte(&self, modele: &str, jetons: u32) {
        self.compte_a(modele, jetons, Instant::now());
    }

    /// Note des jetons comptés à un instant donné.
    pub(super) fn compte_a(&self, modele: &str, jetons: u32, instant: Instant) {
        if let Ok(mut modeles) = self.modeles.lock() {
            modeles
                .entry(modele.to_string())
                .or_default()
                .compte(jetons, instant);
        }
    }

    /// Ce que les fenêtres portent, pour l'écrire à l'arrêt.
    pub(super) fn exporter(&self) -> Vec<FenetreExportee> {
        let Ok(modeles) = self.modeles.lock() else {
            return Vec::new();
        };
        let maintenant = Instant::now();
        modeles
            .iter()
            .map(|(modele, fenetre)| FenetreExportee {
                modele: modele.clone(),
                entrees: fenetre.exporter(maintenant),
            })
            .filter(|export| !export.entrees.is_empty())
            .collect()
    }

    /// Repose les fenêtres lues au démarrage. `ecrit_depuis` est le temps passé
    /// entre l'écriture du fichier et maintenant : il s'ajoute à l'âge de
    /// chaque entrée, ce qui écarte celles sorties de la minute entre-temps.
    /// Rend les jetons repris et le nombre de modèles concernés.
    pub(super) fn importer(
        &self,
        exportees: Vec<FenetreExportee>,
        ecrit_depuis: Duration,
    ) -> (u64, usize) {
        let Ok(mut modeles) = self.modeles.lock() else {
            return (0, 0);
        };
        let maintenant = Instant::now();
        let (mut jetons_repris, mut modeles_repris) = (0_u64, 0_usize);

        for export in exportees {
            let fenetre = modeles.entry(export.modele).or_default();
            let avant = fenetre.total_compte();
            for (age_ms, jetons) in export.entrees {
                let age = Duration::from_millis(age_ms) + ecrit_depuis;
                fenetre.importer(age, jetons, maintenant);
            }
            let repris = fenetre.total_compte() - avant;
            if repris > 0 {
                jetons_repris += repris;
                modeles_repris += 1;
            }
        }
        (jetons_repris, modeles_repris)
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

/// Ce qu'une fenêtre porte au moment de l'écrire : par modèle, l'âge de chaque
/// entrée en millisecondes et ses jetons. `Instant` n'étant pas sérialisable,
/// c'est l'âge qui voyage.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct FenetreExportee {
    pub modele: String,
    pub entrees: Vec<(u64, u32)>,
}

/// Place prise dans la fenêtre d'un modèle, à confirmer quand Albert a répondu.
///
/// Simple jeton : la lâcher ne rend rien, la place sort d'elle-même au bout
/// d'une minute. Elle voyage jusqu'à `usage.prompt_tokens`, seul endroit où
/// l'estimation devient un compte réel.
pub struct Reservation {
    modele: String,
    id: u64,
    /// Jetons prédits à l'envoi, ceux que porte l'entrée de la fenêtre.
    jetons: u32,
    /// Taille du corps envoyé et conversation dont il est un tour : de quoi
    /// apprendre la prédiction quand Albert aura rendu son compte.
    octets: usize,
    cle: u64,
    /// Temps passé à attendre le portillon avant l'envoi, zéro sans retenue.
    /// Un 429 derrière une retenue dit que le plafond appliqué est faux.
    attente: Duration,
}

impl Reservation {
    /// Le nom de la fenêtre qui porte cette requête.
    pub(crate) fn modele(&self) -> &str {
        &self.modele
    }

    pub(super) fn marquer_attente(&mut self, attente: Duration) {
        self.attente = attente;
    }

    pub(super) fn retenue(&self) -> bool {
        !self.attente.is_zero()
    }

    /// Temps passé à attendre le portillon, retiré de la durée de génération.
    pub fn attente(&self) -> Duration {
        self.attente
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
