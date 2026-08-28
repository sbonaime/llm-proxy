//! # Ce que le proxy mesure appel par appel, modèle par modèle
//!
//! Totaux cumulés, fenêtre glissante d'une minute sur les jetons d'entrée, et
//! distribution des latences sur cette même fenêtre.
//!
//! La fenêtre glissante est la mesure qui justifie ce module. Les quotas
//! d'Albert comptent les jetons d'entrée par minute, 246 000 sur
//! `DeepSeek-V4-Flash`, et rien ne permettait de voir la saturation venir :
//! elle se constatait sur un 429, une fois la requête refusée. Les totaux
//! cumulés, eux, ne se comparent à aucune limite ; ils situent l'activité d'une
//! session.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Largeur de la fenêtre glissante, calée sur celle des quotas d'Albert.
pub(super) const FENETRE_QUOTA: Duration = Duration::from_secs(60);

/// Appels mesurés avant de publier un débit de référence. En deçà, un modèle
/// interrogé deux fois passerait pour ralenti à la moindre réponse laborieuse.
const APPELS_MIN_REFERENCE: u64 = 5;

/// Un appel abouti à Albert, tel que le backend le rapporte.
pub struct AppelAlbert<'a> {
    pub modele: &'a str,
    /// Client à l'origine de l'appel, normalisé depuis son `User-Agent`.
    /// Sans lui, deux agents sur le même modèle sont indiscernables.
    pub client: &'a str,
    pub jetons_entree: u32,
    pub jetons_sortie: u32,
    pub duree: Duration,
    /// Part de la fenêtre de contexte occupée, quand celle-ci est connue.
    pub occupation_contexte_pct: Option<u32>,
}

/// Ce que le proxy a mesuré pour un modèle donné.
#[derive(Default)]
pub(super) struct StatsModele {
    requetes: u64,
    jetons_entree: u64,
    jetons_sortie: u64,
    derniere_duree_ms: u64,
    /// Plus forte occupation de la fenêtre de contexte observée.
    pic_contexte_pct: Option<u32>,
    /// Appels de la dernière minute : instant, jetons d'entrée, durée, jetons
    /// de sortie.
    recents: VecDeque<(Instant, u32, u64, u32)>,
    /// Requêtes parties mais pas encore comptées : instant, jetons estimés,
    /// identifiant de réservation.
    ///
    /// Sans elles, deux requêtes concurrentes voient la même place libre et
    /// partent ensemble. La place est donc prise à l'envoi sur une estimation,
    /// et rendue quand Albert a répondu avec le compte réel.
    ///
    /// Elles s'écoulent avec la même fenêtre que `recents` : une réservation
    /// jamais rendue, sur un chemin d'erreur oublié, disparaît d'elle-même au
    /// bout d'une minute au lieu de bloquer le modèle.
    reserves: VecDeque<(Instant, u32, u64)>,
    /// Jetons de sortie et durée cumulés, sur les seuls appels qui en ont
    /// produit. Servent de référence au débit du moment : un modèle qui ralentit
    /// se voit en le comparant à son propre ordinaire, pas à un seuil inventé,
    /// les modèles n'ayant pas du tout la même vitesse nominale.
    jetons_sortie_mesures: u64,
    duree_mesuree_ms: u64,
    appels_mesures: u64,
    /// Corrections appliquées aux échanges de ce client. Reste à zéro dans la
    /// vue par modèle, qui partage cette structure : les corrections sont
    /// observées là où l'appelant est connu, pas le modèle retenu.
    corrections: u64,
    /// Réponses de ce modèle qui portaient au moins un appel d'outil, comptées
    /// après le pipeline de correction : ce que le client a vraiment reçu.
    ///
    /// Une réponse est comptée une fois, quel que soit le nombre d'outils
    /// qu'elle appelle. Le zéro veut dire "jamais observé", pas "incapable".
    reponses_outils: u64,
}

/// Instantané d'un modèle, destiné à la sérialisation par la page d'état.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InstantaneModele {
    pub modele: String,
    /// Appels aboutis, ceux dont Albert a renvoyé un `usage`. Un 429 n'est pas
    /// compté ici mais dans `refus_429`.
    pub requetes: u64,
    pub jetons_entree: u64,
    pub jetons_sortie: u64,
    pub derniere_duree_ms: u64,
    pub pic_contexte_pct: Option<u32>,
    /// Jetons d'entrée consommés dans les soixante dernières secondes.
    pub jetons_entree_minute: u64,
    /// Nombre d'appels dans cette même fenêtre.
    ///
    /// Permet de rapporter la marge restante avant saturation à une taille
    /// d'appel réelle, plutôt qu'à une moyenne inventée.
    pub requetes_minute: u64,
    /// Latences médiane et au 95e centile sur cette même fenêtre.
    pub latence_p50_ms: Option<u64>,
    pub latence_p95_ms: Option<u64>,
    /// Jetons de sortie par seconde sur la dernière minute, et sur toute la vie
    /// du processus. Comparer les deux signale un modèle qui ralentit, là où la
    /// latence seule confond une réponse lente et une réponse longue.
    pub debit_minute: Option<u64>,
    pub debit_habituel: Option<u64>,
    /// Débit de l'appel le plus lent de la minute. Loin sous la moyenne, il
    /// signale un modèle irrégulier : le débit d'ensemble reste bon alors que
    /// certaines réponses traînent, ce qu'une session agentique subit de plein
    /// fouet sans que la moyenne le montre.
    pub debit_creux: Option<u64>,
    /// Réponses portant au moins un appel d'outil, corrections comprises.
    /// Zéro veut dire "jamais observé", pas "le modèle n'en est pas capable".
    pub reponses_outils: u64,
}

/// Instantané d'un client, pour la page d'état.
///
/// Pas de pic de contexte ici : il se rapporte à la fenêtre d'un modèle, pas
/// à celui qui l'appelle.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InstantaneClient {
    pub client: String,
    pub requetes: u64,
    /// Corrections appliquées aux échanges de ce client. Un client à zéro sur
    /// beaucoup d'appels n'a rien eu à faire réparer : c'est une réponse en soi
    /// à qui demande ce que le proxy lui apporte.
    pub corrections: u64,
    pub jetons_entree: u64,
    pub jetons_sortie: u64,
    /// Jetons d'entrée consommés dans les soixante dernières secondes.
    pub jetons_entree_minute: u64,
    pub requetes_minute: u64,
    pub latence_p50_ms: Option<u64>,
    pub latence_p95_ms: Option<u64>,
}

impl StatsModele {
    /// Prend en compte un appel.
    /// Note une réponse portant au moins un appel d'outil.
    ///
    /// À part de [`Self::enregistrer`] : l'appel d'outil se constate à la sortie
    /// du pipeline de correction, quand [`AppelAlbert`] a déjà été compté.
    pub(super) fn enregistrer_outils(&mut self) {
        self.reponses_outils += 1;
    }

    pub(super) fn enregistrer(&mut self, appel: &AppelAlbert, maintenant: Instant) {
        self.requetes += 1;
        self.jetons_entree += appel.jetons_entree as u64;
        self.jetons_sortie += appel.jetons_sortie as u64;
        self.derniere_duree_ms = appel.duree.as_millis() as u64;

        if let Some(pct) = appel.occupation_contexte_pct {
            self.pic_contexte_pct = Some(self.pic_contexte_pct.unwrap_or(0).max(pct));
        }

        // Un appel d'outil revient sans jeton de sortie compté par Albert : le
        // retenir écraserait le débit, la durée s'ajoutant sans les jetons.
        if appel.jetons_sortie > 0 {
            self.jetons_sortie_mesures += appel.jetons_sortie as u64;
            self.duree_mesuree_ms += appel.duree.as_millis() as u64;
            self.appels_mesures += 1;
        }

        self.recents.push_back((
            maintenant,
            appel.jetons_entree,
            appel.duree.as_millis() as u64,
            appel.jetons_sortie,
        ));
        self.purger(maintenant);
    }

    /// Construit l'instantané du modèle, en purgeant la fenêtre au passage.
    ///
    /// La purge a lieu ici aussi : sans elle, un modèle qui n'est plus
    /// sollicité afficherait indéfiniment sa dernière minute d'activité comme
    /// si elle était en cours.
    pub(super) fn instantane(&mut self, nom: &str, maintenant: Instant) -> InstantaneModele {
        self.purger(maintenant);

        let mut durees: Vec<u64> = self.recents.iter().map(|(_, _, ms, _)| *ms).collect();
        durees.sort_unstable();

        let (jetons_recents, duree_recente) = self
            .recents
            .iter()
            .filter(|(_, _, _, sortie)| *sortie > 0)
            .fold((0u64, 0u64), |(j, d), (_, _, ms, sortie)| {
                (j + *sortie as u64, d + *ms)
            });

        InstantaneModele {
            debit_minute: debit(jetons_recents, duree_recente),
            debit_creux: self
                .recents
                .iter()
                .filter_map(|(_, _, ms, sortie)| debit(*sortie as u64, *ms))
                .min(),
            debit_habituel: if self.appels_mesures >= APPELS_MIN_REFERENCE {
                debit(self.jetons_sortie_mesures, self.duree_mesuree_ms)
            } else {
                None
            },
            modele: nom.to_string(),
            requetes: self.requetes,
            jetons_entree: self.jetons_entree,
            jetons_sortie: self.jetons_sortie,
            derniere_duree_ms: self.derniere_duree_ms,
            pic_contexte_pct: self.pic_contexte_pct,
            jetons_entree_minute: self.recents.iter().map(|(_, n, _, _)| *n as u64).sum(),
            requetes_minute: self.recents.len() as u64,
            latence_p50_ms: centile(&durees, 50),
            latence_p95_ms: centile(&durees, 95),
            reponses_outils: self.reponses_outils,
        }
    }

    /// Note des corrections appliquées à un échange de ce client.
    pub(super) fn enregistrer_corrections(&mut self, combien: u64) {
        self.corrections += combien;
    }

    /// Construit l'instantané d'un client. Mêmes mesures que pour un modèle,
    /// plus les corrections, que seule cette vue porte.
    pub(super) fn instantane_client(&mut self, nom: &str, maintenant: Instant) -> InstantaneClient {
        let corrections = self.corrections;
        let vue = self.instantane(nom, maintenant);
        InstantaneClient {
            client: vue.modele,
            requetes: vue.requetes,
            corrections,
            jetons_entree: vue.jetons_entree,
            jetons_sortie: vue.jetons_sortie,
            jetons_entree_minute: vue.jetons_entree_minute,
            requetes_minute: vue.requetes_minute,
            latence_p50_ms: vue.latence_p50_ms,
            latence_p95_ms: vue.latence_p95_ms,
        }
    }

    /// Retire de la file les appels sortis de la fenêtre d'une minute.
    ///
    /// Les entrées étant ajoutées dans l'ordre chronologique, il suffit de
    /// retirer en tête tant que la plus ancienne est trop vieille.
    fn purger(&mut self, maintenant: Instant) {
        while let Some((instant, _, _, _)) = self.recents.front() {
            if maintenant.duration_since(*instant) < FENETRE_QUOTA {
                break;
            }
            self.recents.pop_front();
        }
        while let Some((instant, _, _)) = self.reserves.front() {
            if maintenant.duration_since(*instant) < FENETRE_QUOTA {
                return;
            }
            self.reserves.pop_front();
        }
    }

    /// Temps à attendre pour que la fenêtre repasse sous `limite` requêtes.
    ///
    /// Même calcul que pour les jetons, chaque entrée comptant pour une. Les
    /// requêtes en vol comptent aussi : leur réservation vaut occupation.
    pub(super) fn attente_sous_limite_requetes(
        &mut self,
        limite: u64,
        maintenant: Instant,
    ) -> Option<Duration> {
        self.purger(maintenant);

        let mut instants: Vec<Instant> = self
            .recents
            .iter()
            .map(|(instant, _, _, _)| *instant)
            .chain(self.reserves.iter().map(|(instant, _, _)| *instant))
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

    /// Prend la place d'une requête qui part, sur une estimation.
    ///
    /// L'estimation vaut le temps de l'aller-retour : `liberer` la remplace par
    /// le compte réel dès qu'Albert a répondu.
    pub(super) fn reserver(&mut self, jetons: u32, id: u64, maintenant: Instant) {
        self.purger(maintenant);
        self.reserves.push_back((maintenant, jetons, id));
    }

    /// Rend une réservation, que la requête ait abouti ou échoué.
    pub(super) fn liberer(&mut self, id: u64) {
        self.reserves.retain(|(_, _, reserve)| *reserve != id);
    }

    /// Temps à attendre pour que la fenêtre repasse sous `limite` jetons
    /// d'entrée. `None` s'il reste de la place.
    ///
    /// Les entrées sont chronologiques : les retirer par la tête simule
    /// l'écoulement de la fenêtre.
    ///
    /// Les requêtes en vol comptent au même titre que les appels aboutis :
    /// c'est ce qui empêche deux appels simultanés de voir la même place.
    ///
    /// Limite connue : l'estimation d'une requête en vol vaut la taille de son
    /// corps divisée par quatre, la tokenisation réelle n'étant connue qu'au
    /// retour d'Albert. Un écart d'estimation se corrige à la libération.
    pub(super) fn attente_sous_limite(
        &mut self,
        limite: u64,
        maintenant: Instant,
    ) -> Option<Duration> {
        self.purger(maintenant);

        // Les deux files fusionnées par ancienneté : c'est l'ordre dans lequel
        // la place se libère, et donc celui du calcul d'attente.
        let mut fenetre: Vec<(Instant, u64)> = self
            .recents
            .iter()
            .map(|(instant, jetons, _, _)| (*instant, *jetons as u64))
            .chain(
                self.reserves
                    .iter()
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
}

/// Jetons de sortie par seconde, ou `None` faute de mesure exploitable.
///
/// Le plancher d'une seconde reprend celui du journal (`DUREE_MIN_DEBIT`) : en
/// deçà, l'arrondi de la durée fabrique des débits fantaisistes.
fn debit(jetons: u64, duree_ms: u64) -> Option<u64> {
    if jetons == 0 || duree_ms < 1000 {
        return None;
    }
    Some(jetons * 1000 / duree_ms)
}

/// Centile d'une série déjà triée, ou `None` si elle est vide.
///
/// Méthode du plus proche rang, sans interpolation : sur les quelques dizaines
/// de valeurs d'une fenêtre d'une minute, une interpolation donnerait une
/// fausse impression de précision.
fn centile(triees: &[u64], rang: usize) -> Option<u64> {
    if triees.is_empty() {
        return None;
    }
    let position = (triees.len() * rang).div_ceil(100).max(1) - 1;
    triees.get(position).copied()
}

#[cfg(test)]
mod tests;
