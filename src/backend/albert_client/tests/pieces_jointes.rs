//! Lecture des PDF joints, vérifiée sur le corps réellement envoyé à Albert.

use super::corps_transmis;
use crate::models::openai::{
    ChatCompletionRequest, ContentPart, FichierJoint, Message, MessageContent,
};
use base64::Engine;
use serde_json::Map;

/// Une question suivie d'un fichier joint.
fn requete_avec_fichier(nom: &str, mime: &str, octets: &[u8]) -> ChatCompletionRequest {
    let encode = base64::engine::general_purpose::STANDARD.encode(octets);
    ChatCompletionRequest {
        model: "openweight-large".to_string(),
        messages: vec![Message {
            role: "user".to_string(),
            content: Some(MessageContent::Parts(vec![
                ContentPart {
                    part_type: "text".to_string(),
                    text: Some("Que lis-tu ?".to_string()),
                    image_url: None,
                    file: None,
                },
                ContentPart {
                    part_type: "file".to_string(),
                    text: None,
                    image_url: None,
                    file: Some(FichierJoint {
                        filename: Some(nom.to_string()),
                        file_data: Some(format!("data:{mime};base64,{encode}")),
                    }),
                },
            ])),
            tool_calls: None,
            tool_call_id: None,
            name: None,
            reasoning: None,
            reasoning_content: None,
        }],
        tools: None,
        tool_choice: None,
        temperature: None,
        max_tokens: None,
        stream: Some(false),
        extra: Map::new(),
    }
}

/// Un PDF d'une page, écrit à la main : une ligne de texte en Helvetica.
fn pdf_minimal(texte: &str) -> Vec<u8> {
    let contenu = format!("BT /F1 12 Tf 72 720 Td ({texte}) Tj ET");
    let objets = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            contenu.len(),
            contenu
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    ];

    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut decalages = Vec::new();
    for (rang, objet) in objets.iter().enumerate() {
        decalages.push(pdf.len());
        pdf.extend(format!("{} 0 obj\n{}\nendobj\n", rang + 1, objet).bytes());
    }
    let table = pdf.len();
    pdf.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objets.len() + 1).bytes());
    for decalage in decalages {
        pdf.extend(format!("{decalage:010} 00000 n \n").bytes());
    }
    pdf.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            objets.len() + 1,
            table
        )
        .bytes(),
    );
    pdf
}

/// Albert refuse la partie `file` : le texte du PDF part à sa place.
#[tokio::test]
async fn le_texte_d_un_pdf_remplace_le_fichier() {
    let pdf = pdf_minimal("Bonjour Albert 4217");

    let corps = corps_transmis(requete_avec_fichier("note.pdf", "application/pdf", &pdf))
        .await
        .to_string();

    assert!(corps.contains("[PDF note.pdf]"), "{corps}");
    assert!(corps.contains("Bonjour Albert 4217"), "{corps}");
    assert!(!corps.contains("file_data"), "{corps}");
}

/// Un fichier illisible ne bloque pas la requête : une note le dit au modèle.
///
/// Un seul envoi par test : le backend relit la liste des modèles en tâche de
/// fond et écrirait sur le port d'un serveur déjà fermé, repris par un autre
/// test.
async fn verifier_la_note(nom: &str, mime: &str, octets: &[u8]) {
    let corps = corps_transmis(requete_avec_fichier(nom, mime, octets))
        .await
        .to_string();

    let note = format!("[Fichier {nom} joint, que le proxy n'a pas su lire]");
    assert!(corps.contains(&note), "{corps}");
    assert!(!corps.contains("file_data"), "{corps}");
}

#[tokio::test]
async fn un_pdf_casse_laisse_une_note() {
    verifier_la_note("casse.pdf", "application/pdf", b"%PDF-1.4 tronque").await;
}

#[tokio::test]
async fn un_fichier_qui_n_est_pas_un_pdf_laisse_une_note() {
    verifier_la_note("notes.docx", "application/msword", b"PK").await;
}
