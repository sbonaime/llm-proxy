//! # Boucle HTTP avec gestion des 429
//!
//! Combine la classification ([`super::classify`]) et l'état de throttling
//! ([`super::throttle`]) dans une fonction unique exposée à `albert_client` :
//! `execute_with_retry` envoie une requête HTTP, gère le cooldown pré-flight,
//! le backoff adaptatif et la boucle de retries.

mod refus;

use super::throttle::ThrottleState;
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use bytes::Bytes;
use refus::{decalage_backoff, erreur_statut_amont, refus_par_cooldown, traiter_429};
use reqwest::{Client, Response, StatusCode};

/// Longueur maximale (en caractères) du corps d'erreur amont repris dans le
/// message d'erreur du proxy.
///
/// Albert renvoie ses erreurs de validation en y réinjectant la requête
/// entière : sans troncature, une seule ligne de log pèse des dizaines de
/// kilo-octets (tout le prompt système, tous les messages) et noie le motif
/// réel du refus. Cette borne garde le motif, qui vient en tête du corps, et
/// coupe le reste. Le corps complet reste accessible en `RUST_LOG=trace`.
const APERCU_ERREUR_MAX_CHARS: usize = 400;

/// Les deux en-têtes que le proxy pose lui-même sur l'appel à Albert.
///
/// Groupés parce qu'ils voyagent ensemble sur les deux chemins d'envoi.
#[derive(Clone, Copy)]
pub struct EnTetes<'a> {
    pub auth_token: &'a str,
    /// Client d'origine puis proxy, voir `user_agent_sortant`.
    pub user_agent: &'a str,
}

/// Envoie une requête HTTP unique sans retry ni cooldown.
///
/// Utilisé quand la résilience 429 est désactivée via `RETRY_ENABLED=false` :
/// reproduit le comportement historique du proxy (un seul essai, l'erreur
/// remonte directement au client).
///
/// Rend la réponse sans lire son corps : l'appelant décide de le rassembler
/// d'un bloc (`.text()`) ou de le consommer en flux (`.bytes_stream()`).
pub async fn execute_simple(
    client: &Client,
    url: &str,
    en_tetes: EnTetes<'_>,
    body: Bytes,
) -> Result<Response> {
    let response = client
        .post(url)
        .header("Content-Type", "application/json")
        .header("Authorization", format!("Bearer {}", en_tetes.auth_token))
        .header("User-Agent", en_tetes.user_agent)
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

    Ok(response)
}

/// Envoie une requête HTTP à Albert avec gestion complète des 429.
///
/// Refuse localement si un cooldown est armé, décale le backoff après un 429
/// récent, boucle jusqu'à `MAX_RETRIES`, classe chaque refus et mémorise les
/// abandons. `model` sert de clé dans [`ThrottleState`], les quotas d'Albert
/// s'appliquant par routeur.
///
/// Rend la réponse corps non lu : toute la résilience se joue sur les en-têtes,
/// donc avant que le premier octet ne parte vers le client, ce qui laisse le
/// chemin streamé le consommer morceau par morceau.
pub async fn execute_with_retry(
    client: &Client,
    url: &str,
    en_tetes: EnTetes<'_>,
    body: Bytes,
    model: &str,
    throttle: &ThrottleState,
    metriques: &crate::metriques::Metriques,
) -> Result<Response> {
    if let Some(restant) = throttle.cooldown_remaining(model) {
        return Err(refus_par_cooldown(model, restant));
    }

    let backoff_offset = decalage_backoff(model, throttle);
    let mut attempt: u32 = 0;

    loop {
        let response = client
            .post(url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", en_tetes.auth_token))
            .header("User-Agent", en_tetes.user_agent)
            .body(body.clone()) // Bytes::clone() est un Arc::clone(), pas de copie
            .send()
            .await
            .context("Erreur lors de l'envoi de la requête vers Albert")?;

        let status = response.status();

        if status == StatusCode::TOO_MANY_REQUESTS {
            attempt += 1;
            traiter_429(
                response,
                attempt,
                backoff_offset,
                model,
                throttle,
                metriques,
            )
            .await?;
            // `traiter_429` a soit attendu, soit abandonné en renvoyant une
            // erreur : si on revient ici, c'est qu'il a attendu.
            continue;
        }

        if !status.is_success() {
            return Err(erreur_statut_amont(response).await);
        }

        return Ok(response);
    }
}

#[cfg(test)]
mod tests;
