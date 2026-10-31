//! # Ce que le proxy sait de la santé d'Albert
//!
//! La reprise sur panne absorbe les 502 et 503 : plus aucune erreur ne remonte
//! au client et la page d'état n'avait donc plus rien à montrer entre deux
//! requêtes. Cet état-ci comble ce trou.
//!
//! Les pannes sont retenues par modèle. Un 503 ne vise qu'un modèle, quand le
//! reste d'Albert répond ; seul un 502 du frontal les concerne tous et la page
//! le déduit du statut.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Statut d'un frontal qui n'a pas joint son backend : la panne dépasse alors
/// le modèle appelé.
pub const STATUT_FRONTAL: u16 = 502;

/// Pseudo-statut d'une requête restée sans réponse HTTP (délai, connexion) :
/// l'hôte entier est injoignable, pas un seul modèle.
pub const STATUT_RESEAU: u16 = 0;

/// Nombre de pannes gardées au journal.
const INCIDENTS_GARDES: usize = 20;

/// Une panne du journal, telle que `etat.json` et la page la lisent.
#[derive(Debug, PartialEq, Eq, Clone, serde::Serialize, serde::Deserialize)]
pub struct Incident {
    pub modele: String,
    pub statut: u16,
    pub motif: String,
    /// Premier refus, en secondes depuis l'époque.
    pub debut_unix: u64,
    /// Du premier au dernier refus reçu.
    pub duree_secs: u64,
    pub tentatives: u32,
}

/// La panne d'un modèle, telle que la page d'état la lira.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct VueSante {
    pub modele: String,
    /// Dernier statut en échec : 5xx, ou [`STATUT_RESEAU`] sans réponse.
    pub statut: u16,
    /// Motif lisible, extrait du corps quand il en porte un.
    pub motif: String,
    /// Depuis quand la panne dure, pas depuis la dernière tentative.
    pub depuis: Duration,
    /// Nombre de réponses en panne reçues depuis le début.
    pub tentatives: u32,
}

impl VueSante {
    /// Vrai quand la panne vient du frontal ou du réseau, donc touche tout
    /// Albert.
    pub fn touche_tout_albert(&self) -> bool {
        self.statut == STATUT_FRONTAL || self.statut == STATUT_RESEAU
    }
}

/// Une panne en cours.
struct Panne {
    statut: u16,
    motif: String,
    debut: Instant,
    debut_unix: u64,
    /// Dernier refus reçu.
    dernier: Instant,
    tentatives: u32,
}

/// Quand un modèle a répondu pour la dernière fois.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct VueReponse {
    pub modele: String,
    pub depuis: Duration,
}

/// Ce que le proxy sait de chaque modèle d'Albert : lequel est tombé, lequel a
/// déjà répondu. Partagé entre la boucle de reprise qui écrit et la page
/// d'état qui lit.
///
/// Rien n'est retenu pour un modèle jamais appelé : le proxy ne sonde pas
/// Albert, il ne sait que ce qu'il a essayé.
#[derive(Clone, Default)]
pub struct SanteBackend {
    /// Vide tant qu'Albert répond sur tous les modèles appelés.
    pannes: Arc<Mutex<HashMap<String, Panne>>>,
    /// Dernière réponse obtenue, par modèle. Sans expiration : le proxy n'a
    /// rien de plus frais à dire et effacer laisserait croire à un changement.
    reponses: Arc<Mutex<HashMap<String, Instant>>>,
    /// Les pannes terminées, la plus ancienne en tête.
    passees: Arc<Mutex<VecDeque<Incident>>>,
}

impl SanteBackend {
    pub fn new() -> Self {
        Self::default()
    }

    /// Note une réponse en panne pour ce modèle. Garde le départ de la panne en
    /// cours : c'est sa durée totale qui intéresse, pas l'âge de la dernière
    /// tentative.
    pub fn noter_panne(&self, modele: &str, statut: u16, motif: &str) {
        let Ok(mut pannes) = self.pannes.lock() else {
            return;
        };

        match pannes.get_mut(modele) {
            Some(courante) => {
                courante.statut = statut;
                courante.motif = motif.to_string();
                courante.dernier = Instant::now();
                courante.tentatives = courante.tentatives.saturating_add(1);
            }
            None => {
                let maintenant = Instant::now();
                pannes.insert(
                    modele.to_string(),
                    Panne {
                        statut,
                        motif: motif.to_string(),
                        debut: maintenant,
                        debut_unix: maintenant_unix(),
                        dernier: maintenant,
                        tentatives: 1,
                    },
                );
            }
        }
    }

    /// Note qu'Albert a répondu sur ce modèle. N'importe quelle réponse compte,
    /// refus compris : un 429 vient de son application, donc il est debout.
    pub fn noter_reponse(&self, modele: &str) {
        // Le verrou des pannes est rendu avant de prendre celui du journal.
        let terminee = self
            .pannes
            .lock()
            .ok()
            .and_then(|mut pannes| pannes.remove(modele));
        if let Some(panne) = terminee {
            self.archiver(incident(modele, &panne));
        }
        if let Ok(mut reponses) = self.reponses.lock() {
            reponses.insert(modele.to_string(), Instant::now());
        }
    }

    /// Range une panne terminée, en oubliant la plus ancienne au-delà du compte.
    fn archiver(&self, termine: Incident) {
        let Ok(mut passees) = self.passees.lock() else {
            return;
        };
        passees.push_back(termine);
        while passees.len() > INCIDENTS_GARDES {
            passees.pop_front();
        }
    }

    /// Les dernières pannes, la plus récente en tête. Celles en cours y sont :
    /// un arrêt du proxy les ferait sinon oublier.
    pub fn incidents(&self) -> Vec<Incident> {
        let mut tous: Vec<Incident> = self
            .passees
            .lock()
            .map(|passees| passees.iter().cloned().collect())
            .unwrap_or_default();
        if let Ok(pannes) = self.pannes.lock() {
            tous.extend(pannes.iter().map(|(modele, panne)| incident(modele, panne)));
        }

        tous.sort_by(|a, b| {
            b.debut_unix
                .cmp(&a.debut_unix)
                .then(a.modele.cmp(&b.modele))
        });
        tous.truncate(INCIDENTS_GARDES);
        tous
    }

    /// Repose le journal lu dans `etat.json`.
    pub fn reprendre_incidents(&self, mut lus: Vec<Incident>) {
        lus.sort_by_key(|lu| lu.debut_unix);
        if let Ok(mut passees) = self.passees.lock() {
            *passees = lus.into();
        }
    }

    /// Les modèles qui ont déjà répondu et depuis combien de temps.
    pub fn reponses(&self) -> Vec<VueReponse> {
        let Ok(reponses) = self.reponses.lock() else {
            return Vec::new();
        };

        let mut vues: Vec<VueReponse> = reponses
            .iter()
            .map(|(modele, instant)| VueReponse {
                modele: modele.clone(),
                depuis: instant.elapsed(),
            })
            .collect();
        vues.sort_by(|a, b| a.modele.cmp(&b.modele));
        vues
    }

    /// La panne de ce modèle, s'il en a une.
    #[cfg(test)]
    pub fn pour_modele(&self, modele: &str) -> Option<VueSante> {
        let pannes = self.pannes.lock().ok()?;
        let courante = pannes.get(modele)?;
        Some(vue(modele, courante))
    }

    /// Toutes les pannes en cours, par ordre de modèle.
    pub fn instantane(&self) -> Vec<VueSante> {
        let Ok(pannes) = self.pannes.lock() else {
            return Vec::new();
        };

        let mut vues: Vec<VueSante> = pannes
            .iter()
            .map(|(modele, panne)| vue(modele, panne))
            .collect();
        vues.sort_by(|a, b| a.modele.cmp(&b.modele));
        vues
    }
}

fn vue(modele: &str, panne: &Panne) -> VueSante {
    VueSante {
        modele: modele.to_string(),
        statut: panne.statut,
        motif: panne.motif.clone(),
        depuis: panne.debut.elapsed(),
        tentatives: panne.tentatives,
    }
}

fn incident(modele: &str, panne: &Panne) -> Incident {
    Incident {
        modele: modele.to_string(),
        statut: panne.statut,
        motif: panne.motif.clone(),
        debut_unix: panne.debut_unix,
        duree_secs: panne.dernier.duration_since(panne.debut).as_secs(),
        tentatives: panne.tentatives,
    }
}

/// Secondes depuis l'époque, 0 si l'horloge est antérieure.
fn maintenant_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |ecart| ecart.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn au_repos_aucun_modele_n_est_en_panne() {
        let sante = SanteBackend::new();
        assert!(sante.instantane().is_empty());
        assert!(sante.pour_modele("openweight-large").is_none());
    }

    #[test]
    fn une_panne_donne_son_statut_son_motif_et_son_compte() {
        let sante = SanteBackend::new();
        sante.noter_panne("openweight-large", 503, "Model is temporarily unavailable");

        let vue = sante
            .pour_modele("openweight-large")
            .expect("une panne est en cours");
        assert_eq!(vue.statut, 503);
        assert_eq!(vue.motif, "Model is temporarily unavailable");
        assert_eq!(vue.tentatives, 1);
        assert!(!vue.touche_tout_albert());
    }

    /// Le 503 ne vise qu'un modèle : marquer les autres serait faux.
    #[test]
    fn la_panne_d_un_modele_ne_touche_pas_ses_voisins() {
        let sante = SanteBackend::new();
        sante.noter_panne("openweight-large", 503, "indisponible");

        assert!(sante.pour_modele("openweight-code").is_none());
        assert_eq!(sante.instantane().len(), 1);
    }

    /// Un 502 vient du frontal : la page doit pouvoir le dire pour tout Albert.
    #[test]
    fn un_502_est_reconnu_comme_panne_de_frontal() {
        let sante = SanteBackend::new();
        sante.noter_panne("openweight-large", 502, "Bad Gateway");

        let vue = sante
            .pour_modele("openweight-large")
            .expect("une panne est en cours");
        assert!(vue.touche_tout_albert());
    }

    /// Sans réponse HTTP, c'est l'hôte qui manque ; un 500 ne vise que son
    /// modèle.
    #[test]
    fn une_erreur_reseau_touche_tout_albert_un_500_non() {
        let sante = SanteBackend::new();
        sante.noter_panne("a", STATUT_RESEAU, "operation timed out");
        sante.noter_panne("b", 500, "erreur serveur");

        assert!(sante
            .pour_modele("a")
            .expect("panne a")
            .touche_tout_albert());
        assert!(!sante
            .pour_modele("b")
            .expect("panne b")
            .touche_tout_albert());
    }

    /// Le chronomètre date le début de la panne, pas la dernière tentative :
    /// c'est "en panne depuis 5 min" qu'on veut lire, pas "depuis 6 s".
    #[test]
    fn une_seconde_tentative_ne_redemarre_pas_le_chronometre() {
        let sante = SanteBackend::new();
        sante.noter_panne("m", 502, "Bad Gateway");
        std::thread::sleep(Duration::from_millis(20));
        sante.noter_panne("m", 502, "Bad Gateway");

        let vue = sante.pour_modele("m").expect("une panne est en cours");
        assert_eq!(vue.tentatives, 2);
        assert!(
            vue.depuis >= Duration::from_millis(20),
            "le départ a été réinitialisé, reçu {:?}",
            vue.depuis
        );
    }

    /// Le motif suit la dernière réponse : une panne change de nature en cours
    /// de route quand un 502 de frontal devient un 503 de modèle.
    #[test]
    fn le_motif_suit_la_derniere_reponse() {
        let sante = SanteBackend::new();
        sante.noter_panne("m", 502, "Bad Gateway");
        sante.noter_panne("m", 503, "Model is temporarily unavailable");

        let vue = sante.pour_modele("m").expect("une panne est en cours");
        assert_eq!(vue.statut, 503);
        assert_eq!(vue.motif, "Model is temporarily unavailable");
    }

    #[test]
    fn une_reponse_d_albert_efface_la_panne_du_modele() {
        let sante = SanteBackend::new();
        sante.noter_panne("m", 502, "Bad Gateway");
        sante.noter_reponse("m");

        assert!(sante.pour_modele("m").is_none());
        assert!(sante.instantane().is_empty());
    }

    #[test]
    fn au_repos_aucune_reponse_n_est_connue() {
        let sante = SanteBackend::new();
        assert!(sante.reponses().is_empty());
    }

    #[test]
    fn une_reponse_date_le_modele_qui_l_a_servie() {
        let sante = SanteBackend::new();
        sante.noter_reponse("openweight-large");

        let reponses = sante.reponses();
        assert_eq!(reponses.len(), 1);
        assert_eq!(reponses[0].modele, "openweight-large");
    }

    /// Un modèle jamais appelé n'est ni sain ni en panne : on n'en sait rien
    /// et la page ne doit rien affirmer.
    #[test]
    fn un_modele_jamais_appele_reste_inconnu() {
        let sante = SanteBackend::new();
        sante.noter_reponse("openweight-large");

        let connus: Vec<String> = sante.reponses().into_iter().map(|r| r.modele).collect();
        assert!(!connus.contains(&"openweight-code".to_string()));
    }

    /// Une panne survenue après coup n'efface pas le fait que le modèle a déjà
    /// répondu : c'est l'affichage qui donne la priorité au rouge.
    #[test]
    fn une_panne_n_efface_pas_la_derniere_reponse() {
        let sante = SanteBackend::new();
        sante.noter_reponse("m");
        sante.noter_panne("m", 503, "indisponible");

        assert_eq!(sante.reponses().len(), 1);
        assert!(sante.pour_modele("m").is_some());
    }

    #[test]
    fn les_pannes_sont_rendues_par_ordre_de_modele() {
        let sante = SanteBackend::new();
        sante.noter_panne("openweight-medium", 503, "indisponible");
        sante.noter_panne("deepseek-v4-flash", 503, "indisponible");

        let modeles: Vec<String> = sante.instantane().into_iter().map(|v| v.modele).collect();
        assert_eq!(modeles, vec!["deepseek-v4-flash", "openweight-medium"]);
    }

    fn passe(modele: &str, debut_unix: u64) -> Incident {
        Incident {
            modele: modele.to_string(),
            statut: 503,
            motif: "indisponible".to_string(),
            debut_unix,
            duree_secs: 30,
            tentatives: 4,
        }
    }

    /// La panne terminée reste au journal, une seule fois.
    #[test]
    fn une_panne_terminee_reste_au_journal() {
        let sante = SanteBackend::new();
        sante.noter_panne("m", 503, "indisponible");
        sante.noter_panne("m", 502, "Bad Gateway");
        sante.noter_reponse("m");
        sante.noter_reponse("m");

        let journal = sante.incidents();
        assert_eq!(journal.len(), 1);
        let vu = journal.first().expect("une panne au journal");
        assert_eq!(
            (vu.modele.as_str(), vu.statut, vu.tentatives),
            ("m", 502, 2)
        );
        assert_eq!(vu.motif, "Bad Gateway");
        assert!(vu.debut_unix > 0);
    }

    /// Sans cela, une panne jamais suivie d'une réponse disparaît à l'arrêt.
    #[test]
    fn une_panne_en_cours_est_deja_au_journal() {
        let sante = SanteBackend::new();
        sante.noter_panne("m", 503, "indisponible");

        assert_eq!(sante.incidents().len(), 1);
    }

    #[test]
    fn le_journal_ne_garde_que_les_dernieres_pannes() {
        let sante = SanteBackend::new();
        sante.reprendre_incidents((1..=25).rev().map(|rang| passe("m", rang)).collect());
        sante.noter_panne("m", 503, "indisponible");
        sante.noter_reponse("m");

        let debuts: Vec<u64> = sante.incidents().iter().map(|vu| vu.debut_unix).collect();
        assert_eq!(debuts.len(), INCIDENTS_GARDES);
        // La nouvelle en tête, puis les plus récentes des reprises.
        assert_eq!(debuts.get(1), Some(&25));
        assert_eq!(debuts.last(), Some(&7));
    }

    #[test]
    fn un_incident_fait_l_aller_retour_en_json() {
        let avant = passe("openweight-large", 1_760_000_000);
        let texte = serde_json::to_string(&avant).expect("JSON");
        let apres: Incident = serde_json::from_str(&texte).expect("relecture");

        assert_eq!(avant, apres);
    }
}
