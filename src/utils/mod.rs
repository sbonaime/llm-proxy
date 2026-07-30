//! # Utilitaires transverses
//!
//! Fonctions et parseurs sans dépendance sur le reste du proxy :
//! - [`xml_tool_call`] et [`bracket_tool_call`] : reconnaissance des appels
//!   d'outils que certains modèles écrivent en texte au lieu du champ prévu ;
//! - [`json_repair`] : réparation d'arguments JSON tronqués ou mal formés ;
//! - [`joindre_url`] et [`format_body_preview`], définis ici, pour construire
//!   une URL sans doubler les barres obliques et pour tronquer un corps de
//!   requête dans un log sans couper au milieu d'un caractère UTF-8.

pub mod bracket_tool_call;
pub mod json_repair;
pub mod xml_tool_call;

/// Joint une URL de base et un chemin en évitant les doubles slashs.
///
/// Une URL de base configurée avec un slash final (par ex. `ALBERT_API_URL`
/// valant `https://host/v1/`) produirait sinon une adresse du type
/// `https://host/v1//models`, que certains backends et proxys rejettent en 404.
/// On normalise donc les deux morceaux avant de les concaténer.
pub fn joindre_url(base: &str, chemin: &str) -> String {
    format!(
        "{}/{}",
        base.trim_end_matches('/'),
        chemin.trim_start_matches('/')
    )
}

/// Formate un corps de réponse pour l'inclusion dans un message d'erreur,
/// en tronquant sur frontière de **caractère Unicode** plutôt que d'octet.
///
/// Le slicing par octets `&body[..N]` panique si l'octet `N` tombe au
/// milieu d'un caractère UTF-8 multi-octets (situation très probable sur
/// des réponses Albert en français : `é`, `è`, `à`, `ç`...). Cette fonction
/// utilise `chars().take()` pour découper sur frontière de caractère, ce
/// qui rend l'opération sûre quel que soit l'encodage du corps.
pub fn format_body_preview(body: &str, max_chars: usize) -> String {
    let preview: String = body.chars().take(max_chars).collect();
    if preview.len() < body.len() {
        format!("{}...", preview)
    } else {
        preview
    }
}

#[cfg(test)]
mod tests {
    use super::{format_body_preview, joindre_url};

    #[test]
    fn joint_sans_slash_final() {
        assert_eq!(
            joindre_url("https://host/v1", "models"),
            "https://host/v1/models"
        );
    }

    #[test]
    fn normalise_le_slash_final_de_la_base() {
        assert_eq!(
            joindre_url("https://host/v1/", "models"),
            "https://host/v1/models"
        );
    }

    #[test]
    fn normalise_le_slash_initial_du_chemin() {
        assert_eq!(
            joindre_url("https://host/v1/", "/chat/completions"),
            "https://host/v1/chat/completions"
        );
    }

    #[test]
    fn format_body_preview_short_body_unchanged() {
        let preview = format_body_preview("hello", 200);
        assert_eq!(preview, "hello");
    }

    #[test]
    fn format_body_preview_long_ascii_truncated() {
        let body: String = "a".repeat(300);
        let preview = format_body_preview(&body, 200);
        assert_eq!(preview.len(), 203); // 200 chars + "..."
        assert!(preview.ends_with("..."));
        assert!(preview.starts_with(&"a".repeat(200)));
    }

    #[test]
    fn format_body_preview_exactly_at_limit() {
        let body: String = "b".repeat(200);
        let preview = format_body_preview(&body, 200);
        assert_eq!(preview.len(), 200);
        assert!(!preview.ends_with("..."));
    }

    /// Régression du panic UTF-8 : `&body[..200]` paniquait quand l'octet
    /// 200 tombait au milieu d'un caractère UTF-8 multi-octets. Avec
    /// `chars().take(200)`, le découpage se fait sur frontière de caractère
    /// et l'opération est sûre.
    #[test]
    fn format_body_preview_handles_utf8_boundary() {
        // 199 octets ASCII, puis un 'é' (2 octets en UTF-8). Avec un
        // slicing `&body[..200]`, l'octet 200 tomberait au milieu du 'é'
        // → panic. Cette fonction doit retourner sans paniquer.
        let body = format!("{}{}", "x".repeat(199), "é et plus de texte invalide");
        let preview = format_body_preview(&body, 200);
        assert!(preview.starts_with(&"x".repeat(199)));
        assert!(preview.contains('é'));
        assert!(preview.ends_with("..."));
    }
}
