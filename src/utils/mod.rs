//! # Utilitaires transverses
//!
//! Fonctions et parseurs sans dépendance sur le reste du proxy :
//! - [`xml_tool_call`], [`bracket_tool_call`] et [`dsml_tool_call`] :
//!   reconnaissance des appels d'outils que certains modèles écrivent en texte
//!   au lieu du champ prévu ;
//! - [`json_repair`] : réparation d'arguments JSON tronqués ou mal formés ;
//! - [`joindre_url`] et [`format_body_preview`], définis ici, pour construire
//!   une URL sans doubler les barres obliques et pour tronquer un corps de
//!   requête dans un log sans couper au milieu d'un caractère UTF-8.

pub mod bracket_tool_call;
pub mod dsml_tool_call;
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

/// Aperçu d'un corps d'erreur : une seule ligne, sans balises, tronqué sur
/// frontière de caractère Unicode (`&body[..N]` panique au milieu d'un `é`).
///
/// Albert renvoie parfois une page d'erreur nginx dont les `\r` réécrivaient la
/// ligne de journal et dont le client n'affichait que `<html>`. Réduite, elle
/// donne `502 Bad Gateway nginx/1.29.3` : le refus vient du frontal, pas du
/// modèle.
pub fn format_body_preview(body: &str, max_chars: usize) -> String {
    let texte = if body.trim_start().starts_with('<') {
        sans_balises(body)
    } else {
        body.to_string()
    };
    // `split_whitespace` traite d'un coup les espaces, tabulations, `\r` et
    // `\n`, y compris leurs répétitions.
    let compact = texte.split_whitespace().collect::<Vec<_>>().join(" ");

    let preview: String = compact.chars().take(max_chars).collect();
    if preview.len() < compact.len() {
        format!("{}...", preview)
    } else {
        preview
    }
}

/// Retire les balises d'un fragment HTML, sans moteur d'expressions régulières.
///
/// Suffisant pour une page d'erreur de serveur, qui n'a ni script ni attribut
/// contenant un chevron.
fn sans_balises(html: &str) -> String {
    let mut sortie = String::with_capacity(html.len());
    let mut dans_balise = false;
    for caractere in html.chars() {
        match caractere {
            '<' => dans_balise = true,
            '>' => dans_balise = false,
            _ if !dans_balise => sortie.push(caractere),
            _ => {}
        }
    }
    sortie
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

    /// Page d'erreur nginx reçue d'Albert le 2026-08-06. Sans traitement, ses
    /// `\r` réécrivaient la ligne de journal et le client n'affichait
    /// que "<html>".
    #[test]
    fn une_page_d_erreur_nginx_se_reduit_a_son_texte() {
        let corps = "<html>\r\n<head><title>502 Bad Gateway</title></head>\r\n<body>\r\n\
                     <center><h1>502 Bad Gateway</h1></center>\r\n\
                     <hr><center>nginx/1.29.3</center>\r\n</body>\r\n</html>\r\n";

        let apercu = format_body_preview(corps, 400);

        assert_eq!(apercu, "502 Bad Gateway 502 Bad Gateway nginx/1.29.3");
        assert!(!apercu.contains('\r'), "un retour chariot casse la ligne");
        assert!(!apercu.contains('<'), "balise laissée dans l'aperçu");
    }

    /// Un corps JSON n'est pas du HTML : il garde ses chevrons et ses accolades,
    /// seuls ses blancs sont réduits.
    #[test]
    fn un_corps_json_garde_sa_forme() {
        let corps = "{\n  \"detail\": \"246000 input tokens per minute exceeded.\"\n}";

        assert_eq!(
            format_body_preview(corps, 400),
            "{ \"detail\": \"246000 input tokens per minute exceeded.\" }"
        );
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
