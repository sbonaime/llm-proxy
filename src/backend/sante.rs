//! # Ce que le proxy sait de la santé d'Albert
//!
//! La reprise sur panne absorbe les 502 et 503 : plus aucune erreur ne remonte
//! au client, et la page d'état n'avait donc plus rien à montrer entre deux
//! requêtes. Cet état-ci comble ce trou.
//!
//! Les pannes sont retenues par modèle. Un 503 ne vise qu'un modèle, quand le
//! reste d'Albert répond ; seul un 502 du frontal les concerne tous, et la page
//! le déduit du statut.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Statut d'un frontal qui n'a pas joint son backend : la panne dépasse alors
/// le modèle appelé.
pub const STATUT_FRONTAL: u16 = 502;

/// La panne d'un modèle, telle que la page d'état la lira.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct VueSante {
    pub modele: String,
    /// Dernier statut refusé par Albert (502 ou 503).
    pub statut: u16,
    /// Motif lisible, extrait du corps quand il en porte un.
    pub motif: String,
    /// Depuis quand la panne dure, pas depuis la dernière tentative.
    pub depuis: Duration,
    /// Nombre de réponses en panne reçues depuis le début.
    pub tentatives: u32,
}

impl VueSante {
    /// Vrai quand la panne vient du frontal, donc touche tout Albert.
    pub fn touche_tout_albert(&self) -> bool {
        self.statut == STATUT_FRONTAL
    }
}

/// Une panne en cours.
struct Panne {
    statut: u16,
    motif: String,
    debut: Instant,
    tentatives: u32,
}

/// Quand un modèle a répondu pour la dernière fois.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct VueReponse {
    pub modele: String,
    pub depuis: Duration,
}

/// Ce que le proxy sait de chaque modèle d'Albert : lequel est tombé, lequel a
/// déjà répondu. Partagé entre la boucle de reprise, qui écrit, et la page
/// d'état, qui lit.
///
/// Rien n'est retenu pour un modèle jamais appelé : le proxy ne sonde pas
/// Albert, il ne sait que ce qu'il a essayé.
#[derive(Clone, Default)]
pub struct SanteBackend {
    /// Vide tant qu'Albert répond sur tous les modèles appelés.
    pannes: Arc<Mutex<HashMap<String, Panne>>>,
    /// Dernière réponse obtenue, par modèle. Sans expiration : le proxy n'a
    /// rien de plus frais à dire, et effacer laisserait croire à un changement.
    reponses: Arc<Mutex<HashMap<String, Instant>>>,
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
                courante.tentatives = courante.tentatives.saturating_add(1);
            }
            None => {
                pannes.insert(
                    modele.to_string(),
                    Panne {
                        statut,
                        motif: motif.to_string(),
                        debut: Instant::now(),
                        tentatives: 1,
                    },
                );
            }
        }
    }

    /// Note qu'Albert a répondu sur ce modèle. N'importe quelle réponse compte,
    /// refus compris : un 429 vient de son application, donc il est debout.
    pub fn noter_reponse(&self, modele: &str) {
        if let Ok(mut pannes) = self.pannes.lock() {
            pannes.remove(modele);
        }
        if let Ok(mut reponses) = self.reponses.lock() {
            reponses.insert(modele.to_string(), Instant::now());
        }
    }

    /// Les modèles qui ont déjà répondu, et depuis combien de temps.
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

    /// Un modèle jamais appelé n'est ni sain ni en panne : on n'en sait rien,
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
}
