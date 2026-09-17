//! Erreurs rendues au format Anthropic, le seul que Claude Code sait lire.

use crate::http::erreurs::VerdictErreur;
use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// Construit une réponse d'erreur au format Anthropic :
/// `{"type":"error","error":{"type":..,"message":..}}`.
///
/// Indispensable sur `/v1/messages` : Claude Code sait interpréter et afficher
/// ce format, alors qu'une erreur en texte brut le laisse bloqué (retries).
///
/// Le verdict fournit le statut, le `Retry-After` à relayer et la consigne de
/// reprise. Sans lui, un 429 de quota arrivait ici aplati en 502 : le client ne
/// voyait ni le motif réel ni le délai à respecter et relançait aussitôt.
pub(super) fn reponse_erreur(verdict: VerdictErreur, message: &str) -> Response {
    let corps = json!({
        "type": "error",
        "error": {
            "type": type_erreur_anthropic(verdict.statut),
            "message": message,
        }
    });

    let mut reponse = (verdict.statut, Json(corps)).into_response();
    verdict.appliquer(&mut reponse);
    reponse
}

/// Nomme l'erreur selon la nomenclature Anthropic, à partir du statut HTTP.
///
/// Claude Code se sert de ce nom pour choisir son message et son comportement :
/// un `rate_limit_error` ne se traite pas comme un `invalid_request_error`.
pub(super) fn type_erreur_anthropic(statut: StatusCode) -> &'static str {
    match statut.as_u16() {
        400 => "invalid_request_error",
        401 => "authentication_error",
        403 => "permission_error",
        404 => "not_found_error",
        413 => "request_too_large",
        429 => "rate_limit_error",
        529 => "overloaded_error",
        _ => "api_error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::StatusHint;
    use crate::http::message_sans_hint;

    #[tokio::test]
    async fn un_refus_local_ne_dit_pas_statut_http() {
        let erreur = anyhow::Error::new(StatusHint::finalise(400, None))
            .context("Requête trop grosse : plus que le quota d'une minute.");
        let verdict = VerdictErreur {
            statut: StatusCode::BAD_REQUEST,
            retry_after: None,
            client_peut_reessayer: false,
        };

        let reponse = reponse_erreur(verdict, &message_sans_hint(&erreur));
        let octets = axum::body::to_bytes(reponse.into_body(), usize::MAX)
            .await
            .expect("corps lisible");
        let corps: serde_json::Value = serde_json::from_slice(&octets).expect("JSON valide");

        assert_eq!(
            corps["error"]["message"],
            "Requête trop grosse : plus que le quota d'une minute."
        );
    }
}
