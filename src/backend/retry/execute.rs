//! # Boucle HTTP avec gestion des 429
//!
//! Combine la classification ([`super::classify`]) et l'état de throttling
//! ([`super::throttle`]) dans une fonction unique exposée à `albert_client` :
//! `execute_with_retry` envoie une requête HTTP, gère le cooldown pré-flight,
//! le backoff adaptatif et la boucle de retries.

use super::classify::{classify_429, extract_detail, LimitKind, RetryDecision, MAX_RETRIES};
use super::throttle::{
    format_duration_human, ThrottleState, RECENT_429_BACKOFF_OFFSET, RECENT_429_WINDOW,
};
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use bytes::Bytes;
use reqwest::{Client, StatusCode};

/// Longueur maximale (en caractères) du corps d'erreur amont repris dans le
/// message d'erreur du proxy.
///
/// Albert renvoie ses erreurs de validation en y réinjectant la requête
/// entière : sans troncature, une seule ligne de log pèse des dizaines de
/// kilo-octets (tout le prompt système, tous les messages) et noie le motif
/// réel du refus. Cette borne garde le motif, qui vient en tête du corps, et
/// coupe le reste. Le corps complet reste accessible en `RUST_LOG=trace`.
const APERCU_ERREUR_MAX_CHARS: usize = 400;

/// Envoie une requête HTTP unique sans retry ni cooldown.
///
/// Utilisé quand la résilience 429 est désactivée via `RETRY_ENABLED=false` :
/// reproduit le comportement historique du proxy (un seul essai, l'erreur
/// remonte directement au client).
pub async fn execute_simple(
    client: &Client,
    url: &str,
    auth_token: &str,
    body: Bytes,
) -> Result<String> {
    let response = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", auth_token))
        .body(body)
        .send()
        .await
        .context("Erreur lors de l'envoi de la requête vers Albert")?;

    let status = response.status();
    if !status.is_success() {
        let error_text = response.text().await.unwrap_or_else(|e| {
            tracing::warn!("Impossible de lire le corps de l'erreur HTTP: {}", e);
            "Corps d'erreur illisible".to_string()
        });
        tracing::trace!("Corps d'erreur complet: {}", error_text);
        anyhow::bail!(
            "Erreur HTTP {} depuis Albert API: {}",
            status,
            format_body_preview(&error_text, APERCU_ERREUR_MAX_CHARS)
        );
    }

    response
        .text()
        .await
        .context("Impossible de lire le corps de la réponse")
}

/// Envoie une requête HTTP à Albert avec gestion complète des 429.
///
/// - Refuse localement si un cooldown backend est actif (quota long-terme ou
///   saturation persistante).
/// - Décale le backoff initial si un 429 vient juste d'être reçu.
/// - Boucle jusqu'à `MAX_RETRIES` tentatives.
/// - Classifie chaque 429 (RPM/TPM/RPD/TPD) pour décider retry vs abandon.
/// - Mémorise les abandons pour armer un cooldown approprié.
///
/// Renvoie le corps texte de la réponse en cas de succès, ou une erreur
/// `anyhow` détaillée sinon.
pub async fn execute_with_retry(
    client: &Client,
    url: &str,
    auth_token: &str,
    body: Bytes,
    throttle: &ThrottleState,
) -> Result<String> {
    if let Some(remaining) = throttle.cooldown_remaining() {
        let pretty = format_duration_human(remaining);
        tracing::warn!(
            "🛑 Backend en cooldown pour encore {}, requête refusée localement",
            pretty
        );
        // Cooldown local dû au quota : on renvoie un 429 au client, avec le
        // temps restant en Retry-After, pour qu'il attende plutôt que de voir
        // un 500 opaque.
        return Err(
            anyhow::Error::new(crate::backend::StatusHint::with_retry_after(
                429,
                Some(remaining.as_secs().to_string()),
            ))
            .context(format!(
                "Backend Albert en cooldown ({} restantes), quota long-terme ou \
             saturation persistante détectée",
                pretty
            )),
        );
    }

    let backoff_offset = if throttle.was_recently_throttled() {
        tracing::info!(
            "⏱  429 récent (<{}s), backoff initial décalé de +{}",
            RECENT_429_WINDOW.as_secs(),
            RECENT_429_BACKOFF_OFFSET
        );
        RECENT_429_BACKOFF_OFFSET
    } else {
        0
    };

    let mut attempt: u32 = 0;

    loop {
        let response = client
            .post(url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", auth_token))
            .body(body.clone()) // Bytes::clone() est un Arc::clone() -- pas de copie
            .send()
            .await
            .context("Erreur lors de l'envoi de la requête vers Albert")?;

        let status = response.status();

        if status == StatusCode::TOO_MANY_REQUESTS {
            let retry_after_header = response
                .headers()
                .get("Retry-After")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let body = response.text().await.unwrap_or_default();
            attempt += 1;

            let (decision, kind) = classify_429(
                retry_after_header.as_deref(),
                &body,
                attempt + backoff_offset,
            );
            let detail = extract_detail(&body).unwrap_or_else(|| body.trim().to_string());

            handle_429_decision(
                decision,
                kind,
                attempt,
                &detail,
                &body,
                retry_after_header.as_deref(),
                throttle,
            )
            .await?;
            // handle_429_decision either continues (retry) ou bail (abandon).
            // Si on revient ici, c'est qu'il a sleep -- on relance la boucle.
            continue;
        }

        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_else(|e| {
                tracing::warn!("Impossible de lire le corps de l'erreur HTTP: {}", e);
                "Corps d'erreur illisible".to_string()
            });
            tracing::trace!("Corps d'erreur complet: {}", error_text);
            // On propage le statut amont pour que le client le voie tel quel
            // (5xx d'Albert, etc.) au lieu d'un 500 générique.
            return Err(
                anyhow::Error::new(crate::backend::StatusHint::new(status.as_u16())).context(
                    format!(
                        "Erreur HTTP {} depuis Albert API: {}",
                        status,
                        format_body_preview(&error_text, APERCU_ERREUR_MAX_CHARS)
                    ),
                ),
            );
        }

        return response
            .text()
            .await
            .context("Impossible de lire le corps de la réponse");
    }
}

/// Applique la décision issue de `classify_429` :
/// - retry → log warn + sleep + retour `Ok(())` pour relancer la boucle
/// - abandon limite longue → log + bail
/// - retries épuisés → log + bail
async fn handle_429_decision(
    decision: RetryDecision,
    kind: LimitKind,
    attempt: u32,
    detail: &str,
    body: &str,
    retry_after: Option<&str>,
    throttle: &ThrottleState,
) -> Result<()> {
    match decision {
        RetryDecision::RetryAfter(delay) if attempt <= MAX_RETRIES => {
            throttle.record_429();
            tracing::warn!(
                "⚠️ Albert 429 [{}] tentative {}/{} -- \"{}\" → attente {}s",
                kind,
                attempt,
                MAX_RETRIES,
                detail,
                delay.as_secs()
            );
            tokio::time::sleep(delay).await;
            Ok(())
        }
        RetryDecision::Abandon => {
            throttle.record_abandon(&kind);
            tracing::warn!(
                "⚠️ Albert 429 [{}] tentative {} -- \"{}\" → abandon (limite longue)",
                kind,
                attempt,
                detail
            );
            Err(erreur_429(body, retry_after))
        }
        RetryDecision::RetryAfter(_) => {
            // Retries épuisés : on a fait `MAX_RETRIES` retries après l'appel
            // initial et la réponse reste un 429.
            throttle.record_abandon(&kind);
            tracing::warn!(
                "⚠️ Albert 429 [{}] {} retries effectués sans succès -- \"{}\" → abandon",
                kind,
                MAX_RETRIES,
                detail
            );
            Err(erreur_429(body, retry_after))
        }
    }
}

/// Construit l'erreur d'abandon 429, en y attachant le statut à propager au
/// client et l'éventuel `Retry-After` reçu d'Albert.
fn erreur_429(body: &str, retry_after: Option<&str>) -> anyhow::Error {
    anyhow::Error::new(crate::backend::StatusHint::with_retry_after(
        429,
        retry_after.map(str::to_string),
    ))
    .context(format!(
        "Erreur HTTP 429 depuis Albert API: {}",
        format_body_preview(body, APERCU_ERREUR_MAX_CHARS)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::retry::classify::Resource;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn empty_body() -> Bytes {
        Bytes::from_static(b"{}")
    }

    fn url_for(server: &MockServer) -> String {
        format!("{}/v1/chat/completions", server.uri())
    }

    #[tokio::test]
    async fn execute_with_retry_success_first_try() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
            .mount(&server)
            .await;

        let client = Client::new();
        let throttle = ThrottleState::new();
        let result =
            execute_with_retry(&client, &url_for(&server), "tok", empty_body(), &throttle).await;

        assert_eq!(result.unwrap(), "OK");
    }

    #[tokio::test(start_paused = true)]
    async fn execute_with_retry_retry_then_success() {
        let server = MockServer::start().await;
        // 1ère réponse : 429, 2e : 200
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(429).set_body_json(
                    json!({"detail":"10 requests per minute exceeded (remaining: 0)."}),
                ),
            )
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
            .mount(&server)
            .await;

        let client = Client::new();
        let throttle = ThrottleState::new();
        let result =
            execute_with_retry(&client, &url_for(&server), "tok", empty_body(), &throttle).await;

        assert_eq!(result.unwrap(), "OK");
        assert_eq!(server.received_requests().await.unwrap().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn execute_with_retry_exhausted() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(429).set_body_json(
                    json!({"detail":"10 requests per minute exceeded (remaining: 0)."}),
                ),
            )
            .mount(&server)
            .await;

        let client = Client::new();
        let throttle = ThrottleState::new();
        let result =
            execute_with_retry(&client, &url_for(&server), "tok", empty_body(), &throttle).await;

        assert!(result.is_err());
        // 1 appel initial + MAX_RETRIES tentatives = MAX_RETRIES+1 appels
        assert_eq!(
            server.received_requests().await.unwrap().len(),
            (MAX_RETRIES + 1) as usize
        );
    }

    #[tokio::test]
    async fn execute_with_retry_immediate_abandon_on_perday() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(
                ResponseTemplate::new(429).set_body_json(
                    json!({"detail":"500 requests per day exceeded (remaining: 0)."}),
                ),
            )
            .mount(&server)
            .await;

        let client = Client::new();
        let throttle = ThrottleState::new();
        let result =
            execute_with_retry(&client, &url_for(&server), "tok", empty_body(), &throttle).await;

        assert!(result.is_err());
        // Un seul appel : abandon immédiat, pas de retry
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
        // Le cooldown doit être armé (TPD reset au prochain minuit UTC)
        assert!(throttle.cooldown_remaining().is_some());
    }

    #[tokio::test]
    async fn execute_with_retry_cooldown_pre_flight_blocks() {
        let server = MockServer::start().await;
        // Aucun mock posé : si la requête atteint le serveur, elle échouera
        // mais on ne veut même pas qu'elle parte.

        let client = Client::new();
        let throttle = ThrottleState::new();
        // Arme le cooldown manuellement
        throttle.record_abandon(&LimitKind::PerDay(Resource::Tokens));

        let result =
            execute_with_retry(&client, &url_for(&server), "tok", empty_body(), &throttle).await;

        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(
            err.contains("cooldown"),
            "le message d'erreur doit mentionner cooldown, reçu: {}",
            err
        );
        // Aucune requête ne doit avoir atteint le serveur
        assert_eq!(server.received_requests().await.unwrap().len(), 0);
    }

    #[tokio::test]
    async fn execute_simple_no_retry_on_429() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(429).set_body_string("nope"))
            .mount(&server)
            .await;

        let client = Client::new();
        let result = execute_simple(&client, &url_for(&server), "tok", empty_body()).await;

        assert!(result.is_err());
        // Une seule tentative, pas de retry
        assert_eq!(server.received_requests().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn execute_simple_success() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/v1/chat/completions"))
            .respond_with(ResponseTemplate::new(200).set_body_string("OK"))
            .mount(&server)
            .await;

        let client = Client::new();
        let result = execute_simple(&client, &url_for(&server), "tok", empty_body()).await;

        assert_eq!(result.unwrap(), "OK");
    }
}
