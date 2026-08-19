//! # Du diagnostic interne aux en-têtes de la réponse d'erreur
//!
//! Rassemble ce que tous les endpoints doivent décider de la même façon quand
//! une requête échoue : quel statut renvoyer, quel `Retry-After` relayer, et
//! s'il faut demander au client de ne pas relancer lui-même.
//!
//! Ce dernier point est le plus important en pratique. Le proxy encaisse déjà
//! les 429 d'Albert pour le compte du client (backoff, cooldown) ; si le client
//! relance de son côté après l'échec final, deux boucles de reprise se
//! superposent et consomment deux fois le quota que le proxy venait de
//! protéger. L'en-tête `x-should-retry: false` coupe la boucle du client, le
//! proxy gardant la charge de la reprise.

use crate::backend::StatusHint;
use axum::http::{header, HeaderName, HeaderValue, StatusCode};
use axum::response::Response;

/// En-tête par lequel le proxy demande au client de ne pas réessayer.
///
/// Convention du SDK Anthropic, comprise par Claude Code : la valeur `false`
/// désarme sa boucle de reprise pour cette réponse précise.
const ENTETE_SHOULD_RETRY: &str = "x-should-retry";

/// Statuts pour lesquels réessayer ne peut rien changer, quel que soit le
/// diagnostic du backend : la requête elle-même est en cause (mal formée,
/// non authentifiée, interdite, introuvable, invalide).
const STATUTS_SANS_ESPOIR: [u16; 5] = [400, 401, 403, 404, 422];

/// Ce que la couche HTTP doit renvoyer au client pour une erreur donnée.
pub(super) struct VerdictErreur {
    /// Statut HTTP à renvoyer.
    pub statut: StatusCode,
    /// Valeur de `Retry-After` à relayer, si le backend en connaît une.
    pub retry_after: Option<String>,
    /// Faux si le client ne doit pas relancer la requête de lui-même.
    pub client_peut_reessayer: bool,
}

/// Analyse une erreur interne pour en tirer le verdict à renvoyer.
///
/// Le backend attache un [`StatusHint`] à ses erreurs : sans lui, la couche
/// HTTP ne saurait pas distinguer un 429 de quota d'une panne réseau et
/// répondrait `statut_defaut` dans les deux cas.
pub(super) fn analyser(erreur: &anyhow::Error, statut_defaut: StatusCode) -> VerdictErreur {
    let indice = erreur.downcast_ref::<StatusHint>();

    let statut = indice
        .and_then(|hint| StatusCode::from_u16(hint.code).ok())
        .unwrap_or(statut_defaut);

    // Deux raisons de couper la reprise du client : le backend a déjà tranché,
    // ou le statut lui-même n'a aucune chance de changer à la relance.
    let backend_a_tranche = indice.is_some_and(|hint| !hint.client_peut_reessayer);
    let statut_sans_espoir = STATUTS_SANS_ESPOIR.contains(&statut.as_u16());

    VerdictErreur {
        statut,
        retry_after: indice.and_then(|hint| hint.retry_after.clone()),
        client_peut_reessayer: !backend_a_tranche && !statut_sans_espoir,
    }
}

impl VerdictErreur {
    /// Verdict d'une erreur que le proxy a lui-même produite, sans appel amont.
    ///
    /// Sert aux refus immédiats : une requête que le proxy n'arrive pas à
    /// désérialiser ne deviendra pas valide en étant renvoyée telle quelle.
    pub(super) fn sans_espoir(statut: StatusCode) -> Self {
        VerdictErreur {
            statut,
            retry_after: None,
            client_peut_reessayer: false,
        }
    }

    /// Pose sur la réponse les en-têtes déduits du verdict.
    pub(super) fn appliquer(&self, reponse: &mut Response) {
        let entetes = reponse.headers_mut();

        if let Some(retry_after) = &self.retry_after {
            if let Ok(valeur) = HeaderValue::from_str(retry_after) {
                entetes.insert(header::RETRY_AFTER, valeur);
            }
        }

        if !self.client_peut_reessayer {
            entetes.insert(
                HeaderName::from_static(ENTETE_SHOULD_RETRY),
                HeaderValue::from_static("false"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erreur_sans_indice_prend_le_statut_par_defaut() {
        let erreur = anyhow::anyhow!("panne réseau");
        let verdict = analyser(&erreur, StatusCode::BAD_GATEWAY);

        assert_eq!(verdict.statut, StatusCode::BAD_GATEWAY);
        assert!(verdict.retry_after.is_none());
        // Une panne passagère : le client garde le droit de réessayer.
        assert!(verdict.client_peut_reessayer);
    }

    #[test]
    fn le_statut_du_backend_prime_sur_le_defaut() {
        let erreur = anyhow::Error::new(StatusHint::new(503)).context("Albert indisponible");
        let verdict = analyser(&erreur, StatusCode::BAD_GATEWAY);

        assert_eq!(verdict.statut, StatusCode::SERVICE_UNAVAILABLE);
        assert!(verdict.client_peut_reessayer);
    }

    #[test]
    fn un_abandon_du_proxy_coupe_la_reprise_du_client() {
        let erreur = anyhow::Error::new(StatusHint::finalise(429, Some("42".to_string())))
            .context("retries épuisés");
        let verdict = analyser(&erreur, StatusCode::BAD_GATEWAY);

        assert_eq!(verdict.statut, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(verdict.retry_after.as_deref(), Some("42"));
        assert!(!verdict.client_peut_reessayer);
    }

    /// Un 429 encore rattrapable laisse au client la main : c'est seulement
    /// l'abandon final du proxy qui désarme sa boucle de reprise.
    #[test]
    fn un_429_non_final_laisse_la_reprise_ouverte() {
        let erreur = anyhow::Error::new(StatusHint::new(429)).context("quota");
        let verdict = analyser(&erreur, StatusCode::BAD_GATEWAY);

        assert!(verdict.client_peut_reessayer);
    }

    #[test]
    fn un_statut_sans_espoir_coupe_la_reprise_meme_sans_verdict_du_backend() {
        for code in [400, 401, 403, 404, 422] {
            let erreur = anyhow::Error::new(StatusHint::new(code)).context("refus");
            let verdict = analyser(&erreur, StatusCode::BAD_GATEWAY);

            assert!(!verdict.client_peut_reessayer, "statut {}", code);
        }
    }

    #[test]
    fn les_entetes_du_verdict_sont_poses_sur_la_reponse() {
        let verdict = VerdictErreur {
            statut: StatusCode::TOO_MANY_REQUESTS,
            retry_after: Some("30".to_string()),
            client_peut_reessayer: false,
        };

        let mut reponse = Response::new(axum::body::Body::empty());
        verdict.appliquer(&mut reponse);

        let entetes = reponse.headers();
        assert_eq!(entetes[header::RETRY_AFTER], "30");
        assert_eq!(entetes[ENTETE_SHOULD_RETRY], "false");
    }

    #[test]
    fn une_reprise_autorisee_n_ajoute_pas_l_entete() {
        let verdict = VerdictErreur {
            statut: StatusCode::SERVICE_UNAVAILABLE,
            retry_after: None,
            client_peut_reessayer: true,
        };

        let mut reponse = Response::new(axum::body::Body::empty());
        verdict.appliquer(&mut reponse);

        assert!(!reponse.headers().contains_key(ENTETE_SHOULD_RETRY));
    }
}
