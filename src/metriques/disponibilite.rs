//! # Disponibilité observée, heure par heure
//!
//! Le reste des métriques ne connaît que deux échelles : les cumuls depuis le
//! premier démarrage et la fenêtre glissante d'une minute. Rien entre les
//! deux, alors que la question posée à une page de statut est "est-ce que ça
//! a tenu aujourd'hui". D'où un seau par heure et par modèle, trois
//! compteurs chacun, sept jours gardés : quelques kilo-octets dans l'`etat.json`
//! déjà écrit toutes les minutes.
//!
//! Mesure passive : ce sont les requêtes réellement passées qui comptent, le
//! proxy ne sonde pas Albert. Un modèle au repos n'a donc aucune mesure, ce
//! que [`InstantaneDispo`] dit par des `None` plutôt que par un "100 %"
//! jamais observé.

use std::time::{SystemTime, UNIX_EPOCH};

/// Durée d'un seau, en secondes.
const SEAU_SECS: u64 = 3600;

/// Nombre de seaux gardés par modèle, soit sept jours.
const SEAUX_MAX: usize = 168;

/// Seaux que couvre l'histogramme du jour : l'heure en cours et les
/// vingt-trois précédentes.
const HEURES_JOUR: u32 = 24;

/// Heure en cours, en secondes Unix alignées sur l'heure.
///
/// Zéro si l'horloge est antérieure à 1970 : une date impossible ne doit pas
/// faire paniquer une métrique.
pub(super) fn heure_courante() -> u64 {
    maintenant_unix() / SEAU_SECS * SEAU_SECS
}

/// L'instant présent en secondes Unix, zéro avant 1970.
pub(super) fn maintenant_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |ecart| ecart.as_secs())
}

/// Ce qu'une heure a vu passer, pour un modèle.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
struct Seau {
    /// Début de l'heure, en secondes Unix.
    heure: u64,
    /// Requêtes abouties.
    aboutis: u64,
    /// Requêtes ayant rencontré une panne d'Albert, comptées une fois chacune
    /// et non une fois par tour de reprise.
    pannes: u64,
    /// Requêtes refusées en 429, comptées une fois chacune elles aussi.
    refus: u64,
    /// Durées des requêtes abouties : leur nombre, leur somme et la plus
    /// longue, en millisecondes. `default` : un `etat.json` d'avant s'y relit.
    #[serde(default)]
    durees: u64,
    #[serde(default)]
    duree_ms: u64,
    #[serde(default)]
    duree_max_ms: u64,
}

/// Historique d'un modèle, un seau par heure où il a servi.
///
/// Les heures creuses n'ont pas de seau : l'absence de mesure n'est pas un
/// zéro et sept jours d'heures vides ne méritent pas d'être écrits.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Disponibilite {
    seaux: Vec<Seau>,
}

impl Disponibilite {
    /// Le seau de `heure`, créé au besoin, le plus ancien évincé au-delà de
    /// [`SEAUX_MAX`].
    ///
    /// Une horloge qui recule pousse un seau hors d'ordre : les fenêtres se
    /// calculent en comparant les heures et non les rangs, le compte reste donc
    /// juste, seule l'éviction perd alors le mauvais seau.
    ///
    /// Rend une option là où un seau vient d'être poussé : le proxy ne panique
    /// pas sur une métrique, une mesure perdue vaut mieux qu'un service à terre.
    fn seau(&mut self, heure: u64) -> Option<&mut Seau> {
        if self.seaux.last().map(|seau| seau.heure) != Some(heure) {
            self.seaux.push(Seau {
                heure,
                ..Seau::default()
            });
            if self.seaux.len() > SEAUX_MAX {
                self.seaux.remove(0);
            }
        }
        self.seaux.last_mut()
    }

    pub(super) fn noter_abouti(&mut self, heure: u64) {
        if let Some(seau) = self.seau(heure) {
            seau.aboutis += 1;
        }
    }

    /// Note la durée d'une requête aboutie, en millisecondes.
    pub(super) fn noter_duree(&mut self, heure: u64, duree_ms: u64) {
        if let Some(seau) = self.seau(heure) {
            seau.durees += 1;
            seau.duree_ms += duree_ms;
            seau.duree_max_ms = seau.duree_max_ms.max(duree_ms);
        }
    }

    pub(super) fn noter_panne(&mut self, heure: u64) {
        if let Some(seau) = self.seau(heure) {
            seau.pannes += 1;
        }
    }

    pub(super) fn noter_refus(&mut self, heure: u64) {
        if let Some(seau) = self.seau(heure) {
            seau.refus += 1;
        }
    }

    /// Cumul des seaux dont l'heure est à `depuis` ou après.
    fn cumul(&self, depuis: u64) -> (u64, u64, u64) {
        self.seaux.iter().filter(|seau| seau.heure >= depuis).fold(
            (0, 0, 0),
            |(aboutis, pannes, refus), seau| {
                (
                    aboutis + seau.aboutis,
                    pannes + seau.pannes,
                    refus + seau.refus,
                )
            },
        )
    }

    /// Les heures du dernier jour qui ont enregistré quelque chose, dans
    /// l'ordre, la plus ancienne d'abord.
    ///
    /// Les autres sont absentes plutôt que rendues à zéro : une heure sans seau
    /// est une heure dont le proxy ne sait rien, faute de trafic ou faute
    /// d'avoir tourné. La page ne doit pas la dessiner comme une heure
    /// calme. Distinguer les deux demanderait un battement d'heure, qui n'aurait
    /// aucun sens par modèle.
    fn heures(&self, debut: u64) -> Vec<HeureDispo> {
        self.seaux
            .iter()
            .filter(|seau| seau.heure >= debut)
            .filter_map(|seau| {
                let rang = u32::try_from((seau.heure - debut) / SEAU_SECS).ok()?;
                (rang < HEURES_JOUR).then_some(HeureDispo {
                    rang,
                    appels: seau.aboutis + seau.pannes,
                    pannes: seau.pannes,
                    latence_ms: seau.duree_ms.checked_div(seau.durees),
                    latence_max_ms: (seau.durees > 0).then_some(seau.duree_max_ms),
                })
            })
            .collect()
    }

    /// Vue sur les trois fenêtres de la page d'état.
    pub(super) fn instantane(&self, heure: u64) -> InstantaneDispo {
        let debut_jour = heure.saturating_sub((HEURES_JOUR as u64 - 1) * SEAU_SECS);
        let (aboutis_jour, pannes_jour, refus_jour) = self.cumul(debut_jour);
        let (aboutis_heure, pannes_heure, _) = self.cumul(heure);
        let (aboutis_semaine, pannes_semaine, _) =
            self.cumul(heure.saturating_sub((SEAUX_MAX as u64 - 1) * SEAU_SECS));

        InstantaneDispo {
            heure_pct: part_sans_panne(aboutis_heure, pannes_heure),
            jour_pct: part_sans_panne(aboutis_jour, pannes_jour),
            semaine_pct: part_sans_panne(aboutis_semaine, pannes_semaine),
            aboutis_jour,
            pannes_jour,
            refus_jour,
            heures: self.heures(debut_jour),
        }
    }
}

/// Disponibilité d'un modèle sur trois fenêtres, telle que la page la lit.
///
/// Les fenêtres se comptent en seaux entiers : l'heure est celle en cours, donc
/// partielle, le jour vaut vingt-trois heures révolues plus celle-ci, la semaine
/// cent soixante-sept. Une approximation assumée, la même que celle des pages de
/// statut qui affichent "24 h".
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct InstantaneDispo {
    /// Part des requêtes comptées n'ayant rencontré aucune panne, en pourcent,
    /// `None` sans aucune requête sur la fenêtre.
    ///
    /// Une requête qui a repris après une panne compte des deux côtés : la
    /// mesure porte sur les requêtes contrariées, pas sur les requêtes perdues.
    pub heure_pct: Option<u32>,
    pub jour_pct: Option<u32>,
    pub semaine_pct: Option<u32>,
    /// Comptes des vingt-quatre dernières heures, qui portent les taux : un
    /// pourcentage sur trois requêtes ne se lit pas comme sur trois cents.
    pub aboutis_jour: u64,
    pub pannes_jour: u64,
    pub refus_jour: u64,
    /// Les heures du dernier jour qui ont enregistré quelque chose, pour
    /// l'histogramme. Les heures muettes n'y sont pas : voir
    /// [`Disponibilite::heures`].
    pub heures: Vec<HeureDispo>,
}

/// Une heure du dernier jour, telle que l'histogramme la dessine.
#[derive(Clone, Debug, serde::Serialize)]
pub struct HeureDispo {
    /// Rang parmi les vingt-quatre barres, 23 étant l'heure en cours.
    pub rang: u32,
    /// Requêtes comptées dans l'heure, ce que dit la hauteur de la barre. Les
    /// refus 429 n'y sont pas : ils ne pèsent pas sur la disponibilité.
    pub appels: u64,
    /// Celles qui ont rencontré une panne, ce que dit la couleur.
    pub pannes: u64,
    /// Durée moyenne et durée la plus longue des requêtes abouties, `None`
    /// sans mesure.
    pub latence_ms: Option<u64>,
    pub latence_max_ms: Option<u64>,
}

/// Part des requêtes n'ayant rencontré aucune panne, `None` sans mesure.
fn part_sans_panne(aboutis: u64, pannes: u64) -> Option<u32> {
    let total = aboutis + pannes;
    if total == 0 {
        return None;
    }
    Some((aboutis * 100 / total) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une heure ronde quelconque, pour n'avoir pas à dépendre de l'horloge.
    const HEURE: u64 = 1_780_000_000 / SEAU_SECS * SEAU_SECS;

    #[test]
    fn sans_mesure_aucun_taux_n_est_affirme() {
        let vue = Disponibilite::default().instantane(HEURE);

        assert_eq!(vue.heure_pct, None);
        assert_eq!(vue.jour_pct, None);
        assert_eq!(vue.semaine_pct, None);
        assert_eq!(vue.aboutis_jour, 0);
    }

    #[test]
    fn les_appels_d_une_meme_heure_tiennent_dans_un_seul_seau() {
        let mut dispo = Disponibilite::default();
        dispo.noter_abouti(HEURE);
        dispo.noter_abouti(HEURE);
        dispo.noter_panne(HEURE);

        assert_eq!(dispo.seaux.len(), 1);
        let vue = dispo.instantane(HEURE);
        assert_eq!(vue.aboutis_jour, 2);
        assert_eq!(vue.pannes_jour, 1);
        // Deux requêtes sur trois n'ont rien rencontré.
        assert_eq!(vue.heure_pct, Some(66));
    }

    #[test]
    fn l_heure_en_cours_ignore_les_heures_precedentes() {
        let mut dispo = Disponibilite::default();
        dispo.noter_panne(HEURE - SEAU_SECS);
        dispo.noter_abouti(HEURE);

        let vue = dispo.instantane(HEURE);
        assert_eq!(vue.heure_pct, Some(100));
        assert_eq!(vue.jour_pct, Some(50));
    }

    #[test]
    fn au_dela_de_vingt_quatre_heures_le_jour_ne_compte_plus() {
        let mut dispo = Disponibilite::default();
        dispo.noter_panne(HEURE - 24 * SEAU_SECS);
        dispo.noter_abouti(HEURE);

        let vue = dispo.instantane(HEURE);
        assert_eq!(vue.jour_pct, Some(100), "la panne est sortie de la fenêtre");
        assert_eq!(vue.semaine_pct, Some(50));
    }

    #[test]
    fn les_refus_429_ne_pesent_pas_sur_la_disponibilite() {
        let mut dispo = Disponibilite::default();
        dispo.noter_abouti(HEURE);
        dispo.noter_refus(HEURE);

        let vue = dispo.instantane(HEURE);
        assert_eq!(vue.jour_pct, Some(100), "un quota n'est pas une panne");
        assert_eq!(vue.refus_jour, 1);
    }

    /// Le cas de la machine éteinte dix heures : les heures sans seau ne
    /// figurent pas dans l'histogramme, au lieu d'y être à zéro. Un proxy
    /// arrêté n'est pas une heure calme et la page ne doit pas les confondre.
    #[test]
    fn les_heures_sans_releve_manquent_au_lieu_d_etre_a_zero() {
        let mut dispo = Disponibilite::default();
        dispo.noter_abouti(HEURE - 23 * SEAU_SECS);
        dispo.noter_panne(HEURE - 10 * SEAU_SECS);
        dispo.noter_abouti(HEURE);
        // Hors fenêtre : la veille n'a pas de barre.
        dispo.noter_abouti(HEURE - 30 * SEAU_SECS);

        let heures = dispo.instantane(HEURE).heures;
        let rangs: Vec<u32> = heures.iter().map(|heure| heure.rang).collect();
        assert_eq!(rangs, vec![0, 13, 23], "23 est l'heure en cours");
        assert_eq!(heures[1].appels, 1);
        assert_eq!(heures[1].pannes, 1);
    }

    /// Une heure où seuls des 429 sont tombés a bien un seau, mais aucun appel :
    /// la barre reste au ras du sol sans disparaître, le proxy tournait.
    #[test]
    fn une_heure_de_refus_seuls_garde_sa_barre() {
        let mut dispo = Disponibilite::default();
        dispo.noter_refus(HEURE);

        let heures = dispo.instantane(HEURE).heures;
        assert_eq!(heures.len(), 1);
        assert_eq!(heures[0].appels, 0);
    }

    #[test]
    fn au_dela_de_sept_jours_les_seaux_les_plus_vieux_sont_evinces() {
        let mut dispo = Disponibilite::default();
        for rang in 0..(SEAUX_MAX as u64 + 10) {
            dispo.noter_abouti(HEURE + rang * SEAU_SECS);
        }

        assert_eq!(dispo.seaux.len(), SEAUX_MAX);
        assert_eq!(dispo.seaux[0].heure, HEURE + 10 * SEAU_SECS);
    }

    #[test]
    fn chaque_heure_garde_sa_duree_moyenne_et_la_plus_longue() {
        let mut dispo = Disponibilite::default();
        dispo.noter_duree(HEURE - SEAU_SECS, 1000);
        dispo.noter_duree(HEURE - SEAU_SECS, 5000);
        dispo.noter_duree(HEURE, 800);

        let heures = dispo.instantane(HEURE).heures;
        assert_eq!(heures[0].latence_ms, Some(3000));
        assert_eq!(heures[0].latence_max_ms, Some(5000));
        assert_eq!(heures[1].latence_ms, Some(800));
    }

    /// Un seau d'avant, ou une heure de pannes seules : aucune durée affirmée.
    #[test]
    fn une_heure_sans_duree_n_en_affiche_pas() {
        let mut dispo = Disponibilite::default();
        dispo.noter_abouti(HEURE);

        let heures = dispo.instantane(HEURE).heures;
        assert_eq!(heures[0].latence_ms, None);
        assert_eq!(heures[0].latence_max_ms, None);
    }

    #[test]
    fn un_seau_ecrit_avant_les_durees_se_relit() {
        let ancien = r#"{"seaux":[{"heure":3600,"aboutis":2,"pannes":0,"refus":0}]}"#;
        let dispo: Disponibilite = serde_json::from_str(ancien).expect("relecture");

        assert_eq!(dispo.seaux[0].aboutis, 2);
        assert_eq!(dispo.seaux[0].durees, 0);
    }
}
