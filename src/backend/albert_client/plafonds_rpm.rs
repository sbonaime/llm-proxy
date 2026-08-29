//! # Plafond de requêtes par minute, appris des refus
//!
//! `/v1/me/info` déclare les `rpm` du compte par `router_id`, sans dire quel
//! routeur sert quel modèle, et leurs valeurs diffèrent (50, 100, 2000 sur le
//! compte observé le 2026-08-25). Impossible d'en attribuer une sans risquer de
//! brimer un modèle d'un facteur quarante.
//!
//! Le refus, lui, est sans ambiguïté : il arrive en réponse à un modèle précis
//! et cite son plafond. Même source et même raisonnement que la fenêtre de
//! contexte apprise dans [`super::fenetres_contexte`] : la déclaration ne suffit
//! pas, l'observation tranche.
//!
//! Conséquence assumée : il faut un premier 429 pour apprendre. Ce contrôle
//! évite les refus suivants, pas le premier.

use super::AlbertBackend;
use crate::metriques::ReservationTpm;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Attente maximale avant l'envoi quand la fenêtre RPM est pleine.
///
/// Même valeur et même raison que pour les jetons : un peu plus que la fenêtre
/// glissante de 60 s, au-delà de laquelle la saturation vient d'ailleurs.
const ATTENTE_RPM_MAX: Duration = Duration::from_secs(65);

/// Durée de validité d'un plafond appris. Albert change ses quotas sans
/// préavis ; passé ce délai, la valeur est remise en jeu.
const PEREMPTION: Duration = Duration::from_secs(3600);

/// Ce qu'Albert écrit avant le chiffre dans un refus de requêtes par minute :
/// `"10 requests per minute exceeded (remaining: 0)."`.
const MOTIF_RPM: &str = " requests per minute";

/// Plafonds RPM appris, par nom canonique de modèle.
#[derive(Clone, Default)]
pub(super) struct PlafondsRpm {
    appris: Arc<Mutex<HashMap<String, (u32, Instant)>>>,
}

impl PlafondsRpm {
    /// Retient un plafond pour un modèle. Rend vrai si la valeur est nouvelle.
    fn retenir(&self, modele: &str, plafond: u32) -> bool {
        let Ok(mut table) = self.appris.lock() else {
            return false;
        };
        let connu = table
            .get(modele)
            .filter(|(_, pose)| pose.elapsed() < PEREMPTION)
            .map(|(valeur, _)| *valeur);
        table.insert(modele.to_string(), (plafond, Instant::now()));
        connu != Some(plafond)
    }

    /// Plafond connu et encore valide pour ce modèle.
    fn connu(&self, modele: &str) -> Option<u32> {
        let table = self.appris.lock().ok()?;
        table
            .get(modele)
            .filter(|(_, pose)| pose.elapsed() < PEREMPTION)
            .map(|(valeur, _)| *valeur)
    }
}

impl AlbertBackend {
    /// Retient le plafond RPM cité par un refus, pour ne pas y revenir.
    ///
    /// Appelé au même endroit que la correction de fenêtre : le corps du refus
    /// n'est disponible qu'à cet endroit.
    pub(super) fn apprendre_rpm_apres_refus(&self, modele: &str, erreur: &str) {
        let Some(plafond) = rpm_cite(erreur) else {
            return;
        };
        let nom = self.fenetres.nom_canonique(modele);
        let nom = nom.as_deref().unwrap_or(modele);

        if self.plafonds_rpm.retenir(nom, plafond) {
            tracing::warn!(
                "🚦 Plafond de {} appris d'un refus : {} requêtes/min. \
                 Les envois suivants attendront au lieu d'aller chercher un 429.",
                nom,
                plafond
            );
        }
    }

    /// Retient la requête tant que la fenêtre RPM du modèle est pleine.
    ///
    /// Ne réserve rien : la place prise pour les jetons compte aussi pour une
    /// requête, la même entrée servant aux deux comptes.
    pub(super) async fn attendre_place_rpm(&self, modele: &str) {
        let nom = self.fenetres.nom_canonique(modele);
        let nom = nom.as_deref().unwrap_or(modele);

        let Some(limite) = self.plafonds_rpm.connu(nom) else {
            return;
        };
        let Some(attente) = self.metriques.attente_rpm(nom, limite as u64) else {
            return;
        };

        if attente > ATTENTE_RPM_MAX {
            tracing::warn!(
                "⚠  Fenêtre RPM de {} pleine ({} requêtes/min) pour encore {:.1} s, requête envoyée sans attendre",
                nom,
                limite,
                attente.as_secs_f32()
            );
            return;
        }

        tracing::info!(
            "⏳ Fenêtre RPM de {} pleine ({} requêtes/min), attente de {:.1} s avant envoi",
            nom,
            limite,
            attente.as_secs_f32()
        );
        tokio::time::sleep(attente).await;
    }

    /// Enchaîne les deux attentes, jetons puis requêtes, et rend le garde de
    /// place.
    ///
    /// L'ordre importe peu, les deux fenêtres étant indépendantes ; la
    /// réservation vient en dernier pour ne peser sur aucune des deux attentes.
    pub(super) async fn attendre_sa_place(&self, modele: &str, octets: usize) -> ReservationTpm {
        self.attendre_place_rpm(modele).await;
        self.attendre_place_tpm(modele, octets).await
    }
}

/// Extrait le plafond de requêtes par minute cité par Albert dans un refus.
///
/// Le corps a la forme `"10 requests per minute exceeded (remaining: 0)."`. Le
/// chiffre précède le motif, on remonte donc depuis celui-ci.
pub(super) fn rpm_cite(erreur: &str) -> Option<u32> {
    let avant = erreur.split_once(MOTIF_RPM)?.0;
    let chiffres: String = avant
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    chiffres
        .chars()
        .rev()
        .collect::<String>()
        .parse()
        .ok()
        .filter(|&plafond| plafond > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le corps réel d'un refus RPM d'Albert.
    #[test]
    fn le_plafond_est_lu_dans_le_refus() {
        let corps = r#"{"detail":"10 requests per minute exceeded (remaining: 0)."}"#;
        assert_eq!(rpm_cite(corps), Some(10));
    }

    /// Un refus de jetons ne doit pas être pris pour un refus de requêtes : le
    /// motif est différent et le chiffre n'a pas le même sens.
    #[test]
    fn un_refus_de_jetons_n_est_pas_un_plafond_de_requetes() {
        let corps = r#"{"detail":"128000 input tokens per minute exceeded."}"#;
        assert_eq!(rpm_cite(corps), None);
    }

    /// Une limite journalière porte un autre motif et ne doit rien apprendre
    /// ici : la temporisation à la minute n'y répondrait pas.
    #[test]
    fn un_refus_journalier_n_apprend_rien() {
        let corps = r#"{"detail":"500 requests per day exceeded (remaining: 0)."}"#;
        assert_eq!(rpm_cite(corps), None);
    }

    /// Libellé sans chiffre : rien à retenir plutôt qu'un zéro qui bloquerait
    /// le modèle.
    #[test]
    fn un_libelle_sans_chiffre_ne_rend_rien() {
        assert_eq!(
            rpm_cite(r#"{"detail":"requests per minute exceeded."}"#),
            None
        );
    }

    #[test]
    fn un_plafond_appris_se_relit() {
        let plafonds = PlafondsRpm::default();
        assert_eq!(plafonds.connu("m"), None);

        assert!(plafonds.retenir("m", 50), "première valeur, donc nouvelle");
        assert_eq!(plafonds.connu("m"), Some(50));

        assert!(!plafonds.retenir("m", 50), "même valeur, rien de nouveau");
        assert!(plafonds.retenir("m", 100), "valeur changée");
        assert_eq!(plafonds.connu("m"), Some(100));
    }

    /// Un plafond appris pour un modèle ne s'applique pas aux autres : c'est
    /// toute la raison de l'apprendre du refus plutôt que du compte.
    #[test]
    fn un_plafond_ne_deborde_pas_sur_un_autre_modele() {
        let plafonds = PlafondsRpm::default();
        plafonds.retenir("openweight-code", 50);
        assert_eq!(plafonds.connu("openweight-large"), None);
    }

    /// En deçà de la fenêtre, l'attente est tronquée et la requête part vers
    /// un 429 certain.
    #[test]
    fn le_seuil_d_attente_couvre_la_fenetre_glissante() {
        assert!(ATTENTE_RPM_MAX >= crate::metriques::modeles::FENETRE_QUOTA);
    }

    /// Une requête pèse exactement 1 : contrairement aux jetons, sa place est
    /// couverte par le `total < limite` du calcul d'attente, rien à déduire.
    #[tokio::test(start_paused = true)]
    async fn la_fenetre_rpm_pleine_retient_la_requete() {
        let backend = AlbertBackend::new(super::super::tests::config_vers("http://127.0.0.1:1/v1"))
            .expect("backend");
        backend.plafonds_rpm.retenir("m", 2);

        for _ in 0..2 {
            backend
                .metriques
                .enregistrer_appel(crate::metriques::modeles::AppelAlbert {
                    modele: "m",
                    client: "test",
                    jetons_entree: 1,
                    jetons_sortie: 0,
                    duree: Duration::from_secs(1),
                    occupation_contexte_pct: None,
                });
        }

        let depart = tokio::time::Instant::now();
        backend.attendre_place_rpm("m").await;
        assert!(depart.elapsed() > Duration::from_secs(1));
    }

    /// Une place libre ne retient rien : sans ça le portillon ajouterait une
    /// attente à chaque requête.
    #[tokio::test(start_paused = true)]
    async fn une_fenetre_rpm_libre_laisse_passer() {
        let backend = AlbertBackend::new(super::super::tests::config_vers("http://127.0.0.1:1/v1"))
            .expect("backend");
        backend.plafonds_rpm.retenir("m", 2);

        backend
            .metriques
            .enregistrer_appel(crate::metriques::modeles::AppelAlbert {
                modele: "m",
                client: "test",
                jetons_entree: 1,
                jetons_sortie: 0,
                duree: Duration::from_secs(1),
                occupation_contexte_pct: None,
            });

        let depart = tokio::time::Instant::now();
        backend.attendre_place_rpm("m").await;
        assert_eq!(depart.elapsed(), Duration::ZERO);
    }
}
