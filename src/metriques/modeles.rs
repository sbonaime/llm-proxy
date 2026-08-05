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
    /// Appels de la dernière minute : instant, jetons d'entrée, durée.
    recents: VecDeque<(Instant, u32, u64)>,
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
}

/// Instantané d'un client, pour la page d'état.
///
/// Pas de pic de contexte ici : il se rapporte à la fenêtre d'un modèle, pas
/// à celui qui l'appelle.
#[derive(Debug, Clone, serde::Serialize)]
pub struct InstantaneClient {
    pub client: String,
    pub requetes: u64,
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
    pub(super) fn enregistrer(&mut self, appel: &AppelAlbert, maintenant: Instant) {
        self.requetes += 1;
        self.jetons_entree += appel.jetons_entree as u64;
        self.jetons_sortie += appel.jetons_sortie as u64;
        self.derniere_duree_ms = appel.duree.as_millis() as u64;

        if let Some(pct) = appel.occupation_contexte_pct {
            self.pic_contexte_pct = Some(self.pic_contexte_pct.unwrap_or(0).max(pct));
        }

        self.recents.push_back((
            maintenant,
            appel.jetons_entree,
            appel.duree.as_millis() as u64,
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

        let mut durees: Vec<u64> = self.recents.iter().map(|(_, _, ms)| *ms).collect();
        durees.sort_unstable();

        InstantaneModele {
            modele: nom.to_string(),
            requetes: self.requetes,
            jetons_entree: self.jetons_entree,
            jetons_sortie: self.jetons_sortie,
            derniere_duree_ms: self.derniere_duree_ms,
            pic_contexte_pct: self.pic_contexte_pct,
            jetons_entree_minute: self.recents.iter().map(|(_, n, _)| *n as u64).sum(),
            requetes_minute: self.recents.len() as u64,
            latence_p50_ms: centile(&durees, 50),
            latence_p95_ms: centile(&durees, 95),
        }
    }

    /// Construit l'instantané d'un client. Mêmes mesures que pour un modèle,
    /// seule la vue sérialisée diffère.
    pub(super) fn instantane_client(&mut self, nom: &str, maintenant: Instant) -> InstantaneClient {
        let vue = self.instantane(nom, maintenant);
        InstantaneClient {
            client: vue.modele,
            requetes: vue.requetes,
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
        while let Some((instant, _, _)) = self.recents.front() {
            if maintenant.duration_since(*instant) < FENETRE_QUOTA {
                return;
            }
            self.recents.pop_front();
        }
    }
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
mod tests {
    use super::*;

    fn appel(modele: &str, entree: u32, duree_ms: u64, pct: Option<u32>) -> AppelAlbert<'_> {
        AppelAlbert {
            modele,
            client: "test/1.0",
            jetons_entree: entree,
            jetons_sortie: 10,
            duree: Duration::from_millis(duree_ms),
            occupation_contexte_pct: pct,
        }
    }

    #[test]
    fn les_totaux_s_accumulent() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();
        stats.enregistrer(&appel("m", 100, 500, None), maintenant);
        stats.enregistrer(&appel("m", 200, 800, None), maintenant);

        let vue = stats.instantane("m", maintenant);
        assert_eq!(vue.requetes, 2);
        assert_eq!(vue.requetes_minute, 2);
        assert_eq!(vue.jetons_entree, 300);
        assert_eq!(vue.jetons_sortie, 20);
        assert_eq!(vue.derniere_duree_ms, 800);
        assert_eq!(vue.jetons_entree_minute, 300);
    }

    #[test]
    fn le_pic_de_contexte_ne_redescend_pas() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();
        stats.enregistrer(&appel("m", 10, 10, Some(12)), maintenant);
        stats.enregistrer(&appel("m", 10, 10, Some(87)), maintenant);
        stats.enregistrer(&appel("m", 10, 10, Some(3)), maintenant);

        assert_eq!(stats.instantane("m", maintenant).pic_contexte_pct, Some(87));
    }

    #[test]
    fn une_fenetre_inconnue_ne_fausse_pas_le_pic() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();
        stats.enregistrer(&appel("m", 10, 10, None), maintenant);

        assert_eq!(stats.instantane("m", maintenant).pic_contexte_pct, None);
    }

    #[test]
    fn les_appels_hors_fenetre_sortent_des_mesures_glissantes() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();
        stats.enregistrer(&appel("m", 500, 100, None), maintenant);

        // Une minute plus tard, l'appel est sorti de la fenêtre mais reste
        // dans les totaux cumulés.
        let plus_tard = maintenant + FENETRE_QUOTA + Duration::from_secs(1);
        let vue = stats.instantane("m", plus_tard);
        assert_eq!(vue.jetons_entree_minute, 0);
        assert_eq!(vue.requetes_minute, 0);
        assert_eq!(vue.latence_p50_ms, None);
        assert_eq!(vue.jetons_entree, 500);
    }

    #[test]
    fn les_centiles_suivent_la_distribution() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();
        for ms in [100, 200, 300, 400, 5000] {
            stats.enregistrer(&appel("m", 1, ms, None), maintenant);
        }

        let vue = stats.instantane("m", maintenant);
        assert_eq!(vue.latence_p50_ms, Some(300));
        // Le 95e centile isole l'appel lent, que la médiane masque.
        assert_eq!(vue.latence_p95_ms, Some(5000));
    }

    #[test]
    fn une_serie_vide_n_a_pas_de_centile() {
        assert_eq!(centile(&[], 50), None);
    }

    #[test]
    fn un_appel_unique_est_son_propre_centile() {
        assert_eq!(centile(&[42], 50), Some(42));
        assert_eq!(centile(&[42], 95), Some(42));
    }
}
