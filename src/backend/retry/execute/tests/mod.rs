//! Tests de la boucle d'envoi : les refus de quota d'un côté, les pannes amont
//! de l'autre. Les aides communes aux deux restent ici.

mod cooldown;
mod panne;
mod panne_delais;
mod refus;

use super::*;
use crate::backend::sante::SanteBackend;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Modèle témoin des tests et son voisin pour vérifier l'isolation des
/// cooldowns.
const MODELE: &str = "openweight-large";
const AUTRE_MODELE: &str = "DeepSeek-V4-Flash";

/// Palier des tests qui ne s'intéressent pas aux pannes.
const PALIER_PANNE_TEST: std::time::Duration = std::time::Duration::from_secs(60);

fn empty_body() -> Bytes {
    Bytes::from_static(b"{}")
}

fn url_for(server: &MockServer) -> String {
    format!("{}/v1/chat/completions", server.uri())
}

/// Fenêtre de quota libre : la reprise dort son backoff, sans rallonge.
fn sans_attente() -> Option<std::time::Duration> {
    None
}

/// Rien à faire d'un corps de panne : il ne cite aucun plafond.
fn sans_refus(_corps: &str) -> bool {
    false
}

/// Le registre d'un sluicer isolé : la reprise y inscrit son sommeil, personne
/// ne le relit ici.
fn retenir_de_test(prevue: std::time::Duration) -> crate::sluicer::GardeAttente {
    crate::sluicer::Sluicer::pour_test().retenir_reprise("test", prevue)
}

fn retenir_panne_de_test(prevue: std::time::Duration) -> crate::sluicer::GardeAttente {
    crate::sluicer::Sluicer::pour_test().retenir_panne("test", prevue)
}

/// Pas de fenêtre de quota ici : rien à redater au renvoi.
fn sans_renvoi() {}

fn en_tetes() -> EnTetes<'static> {
    EnTetes {
        auth_token: "tok",
        user_agent: "test/1.0 llm-proxy/0.0.0",
    }
}

/// Pose `combien` réponses `statut` portant `corps`, puis un 200.
async fn serveur_en_panne_avec_corps(combien: u64, statut: u16, corps: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(statut).set_body_string(corps))
        .up_to_n_times(combien)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;
    server
}

/// Pose `combien` réponses `statut`, puis un 200.
async fn serveur_en_panne(combien: u64, statut: u16) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(statut).set_body_string("<h1>502 Bad Gateway</h1>"))
        .up_to_n_times(combien)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/v1/chat/completions"))
        .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
        .mount(&server)
        .await;
    server
}

fn suivi_de_panne<'a>(
    throttle: &'a ThrottleState,
    metriques: &'a crate::metriques::Metriques,
    sante: &'a SanteBackend,
    palier: std::time::Duration,
) -> SuiviModele<'a> {
    SuiviModele {
        model: MODELE,
        throttle,
        metriques,
        sante,
        sur_refus: &sans_refus,
        attente: &sans_attente,
        retenir: &retenir_de_test,
        retenir_panne: &retenir_panne_de_test,
        renvoyer: &sans_renvoi,
        intervalle_panne: palier,
    }
}
