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
use anyhow::{Context, Result};
use reqwest::{Client, StatusCode};

/// Envoie une requête HTTP unique sans retry ni cooldown.
///
/// Utilisé quand la résilience 429 est désactivée via `RETRY_ENABLED=false` :
/// reproduit le comportement historique du proxy (un seul essai, l'erreur
/// remonte directement au client).
pub async fn execute_simple(
    client: &Client,
    url: &str,
    auth_token: &str,
    body_bytes: &[u8],
) -> Result<String> {
    let response = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", auth_token))
        .body(body_bytes.to_vec())
        .send()
        .await
        .context("Erreur lors de l'envoi de la requête vers Albert")?;

    let status = response.status();
    if !status.is_success() {
        let error_text = response.text().await.unwrap_or_else(|e| {
            tracing::warn!("Impossible de lire le corps de l'erreur HTTP: {}", e);
            "Corps d'erreur illisible".to_string()
        });
        anyhow::bail!("Erreur HTTP {} depuis Albert API: {}", status, error_text);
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
    body_bytes: &[u8],
    throttle: &ThrottleState,
) -> Result<String> {
    if let Some(remaining) = throttle.cooldown_remaining() {
        let pretty = format_duration_human(remaining);
        tracing::warn!(
            "🛑 Backend en cooldown pour encore {}, requête refusée localement",
            pretty
        );
        anyhow::bail!(
            "Backend Albert en cooldown ({} restantes) — quota long-terme ou \
             saturation persistante détectée",
            pretty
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
            .body(body_bytes.to_vec())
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

            let (decision, kind) =
                classify_429(retry_after_header.as_deref(), &body, attempt + backoff_offset);
            let detail = extract_detail(&body).unwrap_or_else(|| body.trim().to_string());

            handle_429_decision(decision, kind, attempt, &detail, &body, throttle).await?;
            // handle_429_decision either continues (retry) ou bail (abandon).
            // Si on revient ici, c'est qu'il a sleep — on relance la boucle.
            continue;
        }

        if !status.is_success() {
            let error_text = response.text().await.unwrap_or_else(|e| {
                tracing::warn!("Impossible de lire le corps de l'erreur HTTP: {}", e);
                "Corps d'erreur illisible".to_string()
            });
            anyhow::bail!("Erreur HTTP {} depuis Albert API: {}", status, error_text);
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
    throttle: &ThrottleState,
) -> Result<()> {
    match decision {
        RetryDecision::RetryAfter(delay) if attempt <= MAX_RETRIES => {
            throttle.record_429();
            tracing::warn!(
                "⚠️ Albert 429 [{}] tentative {}/{} — « {} » → attente {}s",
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
                "⚠️ Albert 429 [{}] tentative {} — « {} » → abandon (limite longue)",
                kind,
                attempt,
                detail
            );
            anyhow::bail!("Erreur HTTP 429 depuis Albert API: {}", body);
        }
        RetryDecision::RetryAfter(_) => {
            // Retries épuisés
            throttle.record_abandon(&kind);
            tracing::warn!(
                "⚠️ Albert 429 [{}] tentatives épuisées ({}/{}) — « {} » → abandon",
                kind,
                MAX_RETRIES,
                MAX_RETRIES,
                detail
            );
            anyhow::bail!("Erreur HTTP 429 depuis Albert API: {}", body);
        }
    }
}
