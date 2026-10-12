//! Les PDF joints à une conversation.
//!
//! Albert refuse la partie `file` en 400, quel que soit le modèle (mesuré le
//! 2026-10-12). Le proxy en extrait le texte, qui prend sa place.

use crate::models::openai::{ChatCompletionRequest, ContentPart, FichierJoint, MessageContent};
use anyhow::{Context, Result};
use base64::Engine;

/// Remplace chaque fichier joint par son texte.
pub(super) async fn lire_les_fichiers(request: &mut ChatCompletionRequest) {
    for message in &mut request.messages {
        let Some(MessageContent::Parts(parties)) = &mut message.content else {
            continue;
        };
        for partie in parties.iter_mut() {
            let Some(fichier) = partie.file.take() else {
                continue;
            };
            let nom = fichier
                .filename
                .clone()
                .unwrap_or_else(|| "sans nom".to_string());
            let texte = match texte_du_pdf(fichier).await {
                Ok(lu) => {
                    tracing::info!("📄 PDF {} : {} caractères extraits", nom, lu.len());
                    format!("[PDF {}]\n{}", nom, lu)
                }
                Err(erreur) => {
                    tracing::warn!("📄 Fichier {} illisible : {:#}", nom, erreur);
                    format!("[Fichier {} joint, que le proxy n'a pas su lire]", nom)
                }
            };
            *partie = ContentPart {
                part_type: "text".to_string(),
                text: Some(texte),
                image_url: None,
                file: None,
            };
        }
    }
}

/// Le texte d'un PDF en data URI. L'extraction tourne à part : elle peut être
/// longue et paniquer sur un fichier tordu, ce que la tâche encaisse.
async fn texte_du_pdf(fichier: FichierJoint) -> Result<String> {
    let donnees = fichier.file_data.context("fichier sans contenu")?;
    let (entete, encode) = donnees
        .split_once("base64,")
        .context("contenu attendu en data URI base64")?;
    anyhow::ensure!(entete.contains("application/pdf"), "seuls les PDF sont lus");

    let octets = base64::engine::general_purpose::STANDARD
        .decode(encode.trim())
        .context("base64 invalide")?;
    let texte = tokio::task::spawn_blocking(move || pdf_extract::extract_text_from_mem(&octets))
        .await
        .context("l'extraction s'est arrêtée")?
        .context("PDF illisible")?;

    let texte = texte.trim().to_string();
    anyhow::ensure!(!texte.is_empty(), "aucun texte, sans doute un PDF scanné");
    Ok(texte)
}
