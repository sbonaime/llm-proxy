pub mod bracket_tool_call;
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

#[cfg(test)]
mod tests {
    use super::joindre_url;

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
}
