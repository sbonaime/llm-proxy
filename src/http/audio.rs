//! Route `POST /v1/audio/transcriptions` : relais de la transcription Albert.
//!
//! Le formulaire multipart repart tel quel, avec la clé du proxy. Un client de
//! dictée n'a donc pas de clé Albert à gérer.
//!
//! Ni sluicer ni reprise, contrairement au chat : Albert range la transcription
//! dans un routeur à part sans plafond de jetons. L'appel reste même absent de
//! `/v1/me/usage`, donc le compter ici fausserait le témoin d'assiette TPM.

use super::anthropic::passthrough::relayer_reponse;
use super::{AppError, AppState};
use axum::{
    body::Bytes,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use tracing::info;

/// Taille maximale d'un corps de requête, en octets.
///
/// Le corps est mis en mémoire avant d'être relayé et le proxy tourne aussi sur
/// un Raspberry Pi. 25 Mo est la limite d'usage des API Whisper, et le défaut
/// d'axum, 2 Mo, refusait un enregistrement audio comme une longue
/// conversation.
pub(super) const TAILLE_MAX_CORPS: usize = 25 * 1024 * 1024;

/// Handler pour `POST /v1/audio/transcriptions`.
pub(super) async fn transcriptions_handler(
    State(state): State<AppState>,
    entetes: HeaderMap,
    corps: Bytes,
) -> Result<Response, AppError> {
    state
        .backend
        .metriques()
        .enregistrer_endpoint("/v1/audio/transcriptions");

    // Sans le type de contenu, la frontière du multipart est perdue et Albert
    // ne peut plus découper le formulaire.
    let Some(type_contenu) = type_contenu_multipart(&entetes) else {
        return Ok(refus_type_contenu());
    };

    info!("🎙️ Transcription reçue : {} octet(s)", corps.len());

    let amont = state
        .backend
        .poster_transcription(&type_contenu, corps)
        .await?;
    relayer_reponse(amont)
}

/// Rend le `Content-Type` de la requête s'il annonce bien un multipart.
fn type_contenu_multipart(entetes: &HeaderMap) -> Option<String> {
    let valeur = entetes.get(header::CONTENT_TYPE)?.to_str().ok()?;
    if valeur.trim_start().starts_with("multipart/form-data") {
        Some(valeur.to_string())
    } else {
        None
    }
}

/// Réponse à une requête qui n'est pas un formulaire multipart.
fn refus_type_contenu() -> Response {
    (
        StatusCode::BAD_REQUEST,
        "Content-Type multipart/form-data attendu, avec les champs file et model.",
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entetes(type_contenu: &str) -> HeaderMap {
        let mut entetes = HeaderMap::new();
        if let Ok(valeur) = type_contenu.parse() {
            entetes.insert(header::CONTENT_TYPE, valeur);
        }
        entetes
    }

    /// La frontière fait partie de la valeur : la perdre rendrait le corps
    /// illisible pour Albert.
    #[test]
    fn le_type_multipart_est_repris_avec_sa_frontiere() {
        let valeur = "multipart/form-data; boundary=----abc123";
        assert_eq!(
            type_contenu_multipart(&entetes(valeur)),
            Some(valeur.to_string())
        );
    }

    #[test]
    fn un_corps_json_est_refuse() {
        assert_eq!(type_contenu_multipart(&entetes("application/json")), None);
    }

    #[test]
    fn un_type_de_contenu_absent_est_refuse() {
        assert_eq!(type_contenu_multipart(&HeaderMap::new()), None);
    }
}
