//! Tests du portillon : plafonds, fenêtre glissante, attentes, prédiction.
//!
//! Un fichier par thème ; les aides communes restent ici.

mod fenetre;
mod instantane;
mod plafonds_compte;
mod plafonds_journalier;
mod plafonds_refus;
mod portillon;
mod prediction;
mod spreader;

use super::*;

/// Conversation témoin, quand le test ne s'intéresse pas à la prédiction.
const CLE: u64 = 7;

/// Les quotas par minute d'un modèle.
fn routeur(modele: &str, rpm: Option<u32>, tpm: Option<u64>) -> plafonds::QuotaRouteur {
    plafonds::QuotaRouteur {
        modele: modele.to_string(),
        rpm,
        tpm,
        ..Default::default()
    }
}

/// Les quotas de requêtes d'un modèle, par minute et par jour.
fn routeur_jour(modele: &str, rpm: Option<u32>, rpd: Option<u64>) -> plafonds::QuotaRouteur {
    plafonds::QuotaRouteur {
        modele: modele.to_string(),
        rpm,
        rpd,
        ..Default::default()
    }
}

/// Sluicer autonome, sans backend ni compte joignable : les tests posent les
/// plafonds à la main.
fn sluicer_de_test() -> Sluicer {
    sluicer_avec_spreader(true)
}

/// Idem, en choisissant l'état de l'interrupteur du spreader.
fn sluicer_avec_spreader(spreader: bool) -> Sluicer {
    sluicer_avec_lissage(spreader, 0)
}

fn sluicer_avec_lissage(spreader: bool, lissage: u8) -> Sluicer {
    sluicer_avec_rpm(spreader, lissage, HashMap::new())
}

fn sluicer_avec_rpm(spreader: bool, lissage: u8, rpm_config: HashMap<String, u32>) -> Sluicer {
    Sluicer::depuis(
        Client::new(),
        "http://127.0.0.1:1/v1".to_string(),
        "cle_de_test".to_string(),
        spreader,
        lissage,
        80,
        rpm_config,
    )
}
