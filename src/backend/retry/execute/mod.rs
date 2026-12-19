//! # Boucle HTTP avec gestion des 429 et des pannes d'Albert
//!
//! Combine la classification ([`super::classify`]) et l'état de throttling
//! ([`super::throttle`]) dans une fonction unique exposée à `albert_client` :
//! `execute_with_retry` envoie une requête HTTP, gère le cooldown pré-flight,
//! le backoff adaptatif et la boucle de retries.
//!
//! Deux reprises cohabitent et elles ne s'arrêtent pas pareil. Celle des 429
//! abandonne au bout de `MAX_RETRIES`, parce que le quota est notre affaire.
//! Celle des 502/503 ne s'arrête pas : la panne appartient à Albert, on
//! repique jusqu'à son retour ou jusqu'à ce que le client raccroche.

mod refus;

use super::classify::{est_panne_amont, est_saturation};
use super::throttle::ThrottleState;
use crate::backend::sante::STATUT_RESEAU;
use crate::sluicer::GardeAttente;
use crate::utils::format_body_preview;
use anyhow::{Context, Result};
use bytes::Bytes;
use refus::{
    attendre_modele_sature, decalage_backoff, erreur_statut_amont, lire_retry_after,
    refus_par_cooldown, traiter_429, traiter_panne_amont, APERCU_ERREUR_MAX_CHARS,
};
use reqwest::{Client, Response, StatusCode};

/// Les deux en-têtes que le proxy pose lui-même sur l'appel à Albert.
///
/// Groupés parce qu'ils voyagent ensemble sur les deux chemins d'envoi.
#[derive(Clone, Copy)]
pub struct EnTetes<'a> {
    pub auth_token: &'a str,
    /// Client d'origine puis proxy, voir `user_agent_sortant`.
    pub user_agent: &'a str,
}

/// Ce que la reprise sait du modèle appelé.
///
/// Groupés comme [`EnTetes`] : les quatre voyagent ensemble jusqu'au
/// traitement du refus et une signature de huit paramètres est refusée.
#[derive(Clone, Copy)]
pub struct SuiviModele<'a> {
    pub model: &'a str,
    pub throttle: &'a ThrottleState,
    pub metriques: &'a crate::metriques::Metriques,
    /// Quels modèles sont tombés, pour que la page d'état le dise même sans
    /// trafic. Écrit à chaque panne, effacé dès qu'Albert répond.
    pub sante: &'a crate::backend::sante::SanteBackend,
    /// Appelé avec le corps de chaque 429, reprises absorbées comprises. C'est
    /// la seule occasion de lire un plafond que seul le refus nomme. Rend vrai
    /// si relancer ne sert à rien : la requête est alors abandonnée en 400.
    ///
    /// `Sync` pour que le futur reste `Send` : il traverse les `await` de la
    /// boucle et axum exige un handler `Send`.
    pub sur_refus: &'a (dyn Fn(&str) -> bool + Sync),
    /// Temps qu'il reste à attendre avant que la fenêtre de quota rouvre.
    /// Réévalué à chaque refus : le backoff seul renvoie la requête vers un
    /// 429 certain quand la fenêtre est encore pleine.
    pub attente: &'a (dyn Fn() -> Option<std::time::Duration> + Sync),
    /// Inscrit le sommeil qui suit au registre des attentes, le temps qu'il
    /// dure. Sans lui, une requête endormie ici ne se voit nulle part.
    pub retenir: &'a (dyn Fn(std::time::Duration) -> GardeAttente + Sync),
    /// Comme `retenir`, mais pour une panne d'Albert. Séparé pour que la page
    /// d'état distingue "on attend un quota" de "Albert est tombé".
    pub retenir_panne: &'a (dyn Fn(std::time::Duration) -> GardeAttente + Sync),
    /// Intervalle des reprises sur panne une fois le backoff épuisé
    /// (`RETRY_PANNE_INTERVALLE_SECS`).
    pub intervalle_panne: std::time::Duration,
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

/// Envoie une requête HTTP à Albert avec gestion complète des 429 et des
/// pannes amont.
///
/// Refuse localement si un cooldown est armé, décale le backoff après un 429
/// récent, boucle jusqu'à `MAX_RETRIES`, classe chaque refus et mémorise les
/// abandons. `model` sert de clé dans [`ThrottleState`], les quotas d'Albert
/// s'appliquant par routeur. Un 502 ou un 503 est repris sans plafond, sans
/// toucher au throttling : la panne ne vise pas un modèle en particulier.
///
/// Rend la réponse corps non lu : toute la résilience se joue sur les en-têtes,
/// donc avant que le premier octet ne parte vers le client, ce qui laisse le
/// chemin streamé le consommer morceau par morceau.
pub async fn execute_with_retry(
    client: &Client,
    url: &str,
    en_tetes: EnTetes<'_>,
    body: Bytes,
    suivi: SuiviModele<'_>,
) -> Result<Response> {
    if let Some(restant) = suivi.throttle.cooldown_remaining(suivi.model) {
        return Err(refus_par_cooldown(suivi.model, restant));
    }

    let backoff_offset = decalage_backoff(suivi.model, suivi.throttle);
    let mut attempt: u32 = 0;
    let mut pannes: u32 = 0;
    let mut saturations: u32 = 0;

    loop {
        let response = client
            .post(url)
            .header("Content-Type", "application/json")
            .header("Authorization", format!("Bearer {}", en_tetes.auth_token))
            .header("User-Agent", en_tetes.user_agent)
            .body(body.clone()) // Bytes::clone() est un Arc::clone(), pas de copie
            .send()
            .await
            .inspect_err(|erreur| noter_echec(&suivi, pannes, STATUT_RESEAU, &erreur.to_string()))
            .context("Erreur lors de l'envoi de la requête vers Albert")?;

        let status = response.status();

        if est_panne_amont(status.as_u16()) {
            let retry_after = lire_retry_after(&response);
            let corps = response.text().await.unwrap_or_default();
            // Un compteur par cause, chacune a son backoff. `saturating_add` :
            // cette boucle n'a pas de fin.
            if est_saturation(status.as_u16(), &corps) {
                saturations = saturations.saturating_add(1);
                attendre_modele_sature(saturations, retry_after.as_deref(), suivi).await;
            } else {
                pannes = pannes.saturating_add(1);
                traiter_panne_amont(status, &corps, pannes, suivi).await;
            }
            continue;
        }

        // Pas de reprise (le modèle a pu traiter, une reprise facturerait
        // deux fois), mais la page doit montrer le modèle en panne.
        if status.is_server_error() {
            noter_echec(&suivi, pannes, status.as_u16(), "erreur serveur");
            return Err(erreur_statut_amont(response).await);
        }

        // Albert a répondu. Même un refus prouve qu'il est debout : le 429
        // vient de son application, pas d'un frontal en carafe.
        suivi.sante.noter_reponse(suivi.model);

        if status == StatusCode::TOO_MANY_REQUESTS {
            attempt += 1;
            traiter_429(response, attempt, backoff_offset, suivi).await?;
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

/// Note un échec sans reprise. La disponibilité ne compte la requête qu'une
/// fois : si une panne 502/503 l'a déjà comptée, on n'y revient pas.
fn noter_echec(suivi: &SuiviModele<'_>, pannes: u32, statut: u16, motif: &str) {
    suivi.sante.noter_panne(suivi.model, statut, motif);
    if pannes == 0 {
        suivi.metriques.enregistrer_requete_en_panne(suivi.model);
    }
}

#[cfg(test)]
mod tests;
