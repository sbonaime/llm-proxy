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
                return;
            }
            self.recents.pop_front();
        }
    }

    /// Temps à attendre pour que la fenêtre repasse sous `limite` jetons
    /// d'entrée. `None` s'il reste de la place.
    ///
    /// Les entrées sont chronologiques : les retirer par la tête simule
    /// l'écoulement de la fenêtre.
    ///
    /// ponytail: la requête à venir n'est pas comptée, sa taille en jetons
    /// n'étant connue qu'après tokenisation par Albert. Un dépassement d'une
    /// requête peut donc passer.
    pub(super) fn attente_sous_limite(
        &mut self,
        limite: u64,
        maintenant: Instant,
    ) -> Option<Duration> {
        self.purger(maintenant);

        let mut total: u64 = self.recents.iter().map(|(_, n, _, _)| *n as u64).sum();
        if total < limite {
            return None;
        }

        for (instant, jetons, _, _) in self.recents.iter() {
            total -= *jetons as u64;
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

    /// Un appel d'outil revient sans jeton de sortie. Compté dans le débit, sa
    /// durée s'ajouterait sans ses jetons : le modèle paraîtrait ralenti alors
    /// qu'il a répondu vite.
    #[test]
    fn les_appels_sans_jeton_de_sortie_ne_faussent_pas_le_debit() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();

        // Cinq réponses à 20 jetons/s, puis un appel d'outil de dix secondes.
        for _ in 0..5 {
            let mut a = appel("m", 100, 2000, None);
            a.jetons_sortie = 40;
            stats.enregistrer(&a, maintenant);
        }
        let mut outil = appel("m", 100, 10_000, None);
        outil.jetons_sortie = 0;
        stats.enregistrer(&outil, maintenant);

        let vue = stats.instantane("m", maintenant);
        assert_eq!(vue.debit_minute, Some(20));
        assert_eq!(vue.debit_habituel, Some(20));
        // L'appel d'outil n'a pas de débit : il ne peut pas être le creux.
        assert_eq!(vue.debit_creux, Some(20));
    }

    /// Le creux repère l'irrégularité que la moyenne masque : quatre réponses
    /// rapides et une qui traîne donnent un débit d'ensemble encore flatteur.
    #[test]
    fn le_creux_retient_l_appel_le_plus_lent() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();

        for _ in 0..4 {
            let mut rapide = appel("m", 100, 1000, None);
            rapide.jetons_sortie = 40;
            stats.enregistrer(&rapide, maintenant);
        }
        let mut trainard = appel("m", 100, 10_000, None);
        trainard.jetons_sortie = 20;
        stats.enregistrer(&trainard, maintenant);

        let vue = stats.instantane("m", maintenant);
        assert_eq!(vue.debit_creux, Some(2));
        assert!(
            vue.debit_minute.unwrap() > 10,
            "la moyenne masque le trainard"
        );
    }

    /// Sous le seuil de référence, aucun ordinaire n'est publié : la page ne
    /// peut pas crier au ralentissement sur deux appels.
    #[test]
    fn le_debit_habituel_attend_assez_d_appels() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();

        let mut a = appel("m", 100, 2000, None);
        a.jetons_sortie = 40;
        stats.enregistrer(&a, maintenant);

        let vue = stats.instantane("m", maintenant);
        assert_eq!(vue.debit_minute, Some(20));
        assert_eq!(vue.debit_habituel, None);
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

    #[test]
    fn la_fenetre_pleine_donne_le_temps_a_attendre() {
        let mut stats = StatsModele::default();
        let maintenant = Instant::now();

        // Deux appels de 600 jetons, le premier vieux de 50 s, le second de 10 s.
        stats.enregistrer(&appel("m", 600, 10, None), maintenant - Duration::from_secs(50));
        stats.enregistrer(&appel("m", 600, 10, None), maintenant - Duration::from_secs(10));

        // Sous la limite : rien à attendre.
        assert_eq!(stats.attente_sous_limite(2000, maintenant), None);

        // Au-dessus : la sortie du premier appel de la fenêtre suffit à
        // repasser sous la limite, soit 10 s d'attente.
        let attente = stats.attente_sous_limite(1000, maintenant).unwrap();
        assert_eq!(attente.as_secs(), 10);

        // Limite plus basse que le seul appel restant : il faut attendre la
        // sortie des deux, soit 50 s.
        let attente = stats.attente_sous_limite(500, maintenant).unwrap();
        assert_eq!(attente.as_secs(), 50);
    }
}
