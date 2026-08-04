//! Décodage du flux SSE reçu d'Albert.
//!
//! Albert envoie des événements séparés par une ligne vide, chacun portant une
//! ligne `data:` dont la charge est un `chat.completion.chunk` JSON, le tout
//! terminé par `data: [DONE]`. Les octets arrivent en paquets qui ne respectent
//! aucune frontière d'événement : un même paquet peut en contenir trois, ou la
//! moitié d'un seul. Ce module recolle les morceaux.
//!
//! Le tampon est en octets et non en chaîne, parce qu'un paquet peut couper un
//! caractère multi-octets en deux. La recherche du séparateur, elle, se fait sur
//! des octets ASCII, donc sans risque de tomber au milieu d'un caractère.

use crate::models::openai::ChatCompletionChunk;

/// Marqueur de fin de flux, à ne pas confondre avec un chunk.
const FIN_DE_FLUX: &str = "[DONE]";

/// Recolle les paquets d'octets en chunks complets.
#[derive(Default)]
pub(crate) struct DecodeurSse {
    tampon: Vec<u8>,
}

impl DecodeurSse {
    /// Absorbe un paquet d'octets et rend les chunks que ce paquet achève.
    ///
    /// Un événement illisible (JSON invalide, charge inattendue) est signalé et
    /// écarté plutôt que de faire échouer le flux entier : le reste de la
    /// réponse a plus de valeur pour le client que l'abandon.
    pub(crate) fn absorber(&mut self, octets: &[u8]) -> Vec<ChatCompletionChunk> {
        self.tampon.extend_from_slice(octets);

        let mut chunks = Vec::new();
        while let Some((fin_bloc, apres)) = frontiere(&self.tampon) {
            let bloc: Vec<u8> = self.tampon.drain(..apres).collect();
            if let Some(chunk) = decoder_bloc(&bloc[..fin_bloc]) {
                chunks.push(chunk);
            }
        }
        chunks
    }
}

/// Trouve la fin du premier événement complet du tampon.
///
/// Rend deux positions : celle où s'arrête le contenu de l'événement, et celle
/// où commence l'événement suivant (séparateur consommé). Les deux formes de
/// ligne vide sont acceptées, Albert utilisant `\n\n` mais rien n'interdisant à
/// une passerelle intermédiaire de réécrire les fins de ligne.
fn frontiere(tampon: &[u8]) -> Option<(usize, usize)> {
    let position_crlf = trouver(tampon, b"\r\n\r\n").map(|i| (i, i + 4));
    let position_lf = trouver(tampon, b"\n\n").map(|i| (i, i + 2));

    match (position_crlf, position_lf) {
        (Some(crlf), Some(lf)) if crlf.0 < lf.0 => Some(crlf),
        (_, Some(lf)) => Some(lf),
        (crlf, None) => crlf,
    }
}

/// Cherche un motif d'octets dans un tampon.
fn trouver(tampon: &[u8], motif: &[u8]) -> Option<usize> {
    tampon.windows(motif.len()).position(|f| f == motif)
}

/// Décode un événement SSE complet en chunk, ou rien si l'événement ne porte
/// pas de chunk (marqueur de fin, commentaire, événement illisible).
fn decoder_bloc(bloc: &[u8]) -> Option<ChatCompletionChunk> {
    let Ok(texte) = std::str::from_utf8(bloc) else {
        tracing::warn!("Événement SSE non UTF-8 ignoré ({} octets)", bloc.len());
        return None;
    };

    // Les lignes `data:` d'un même événement se concatènent, séparées par un
    // saut de ligne (spécification SSE). Albert n'en émet qu'une, mais s'en
    // tenir à la spécification coûte une ligne.
    let charge = texte
        .lines()
        .filter_map(|ligne| ligne.strip_prefix("data:"))
        .map(|reste| reste.strip_prefix(' ').unwrap_or(reste))
        .collect::<Vec<_>>()
        .join("\n");

    if charge.is_empty() || charge == FIN_DE_FLUX {
        return None;
    }

    match serde_json::from_str::<ChatCompletionChunk>(&charge) {
        Ok(chunk) => Some(chunk),
        Err(e) => {
            tracing::warn!(
                "Chunk SSE illisible ignoré : {} -- charge : {}",
                e,
                crate::utils::format_body_preview(&charge, 200)
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un événement complet, tel qu'Albert l'envoie.
    fn evenement(contenu: &str) -> String {
        format!(
            "data: {{\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\
             \"model\":\"m\",\"choices\":[{{\"index\":0,\"delta\":{{\"content\":\"{}\"}}}}]}}\n\n",
            contenu
        )
    }

    #[test]
    fn un_paquet_contenant_plusieurs_evenements_les_rend_tous() {
        let mut decodeur = DecodeurSse::default();
        let paquet = format!("{}{}", evenement("a"), evenement("b"));

        let chunks = decodeur.absorber(paquet.as_bytes());

        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].choices[0].delta.content.as_deref(), Some("a"));
        assert_eq!(chunks[1].choices[0].delta.content.as_deref(), Some("b"));
    }

    /// Le cas qui justifie l'existence du tampon : un événement à cheval sur
    /// deux paquets TCP ne doit ni être perdu ni faire échouer le décodage.
    #[test]
    fn un_evenement_coupe_en_deux_paquets_est_recolle() {
        let mut decodeur = DecodeurSse::default();
        let complet = evenement("bonjour");
        let (debut, fin) = complet.split_at(30);

        assert!(decodeur.absorber(debut.as_bytes()).is_empty());
        let chunks = decodeur.absorber(fin.as_bytes());

        assert_eq!(chunks.len(), 1);
        assert_eq!(
            chunks[0].choices[0].delta.content.as_deref(),
            Some("bonjour")
        );
    }

    /// Un caractère accentué coupé en deux par la frontière de paquet : c'est
    /// ce que le tampon en octets évite, un tampon en chaîne échouerait ici.
    #[test]
    fn un_caractere_multi_octets_coupe_est_recolle() {
        let mut decodeur = DecodeurSse::default();
        let complet = evenement("été");
        let position = complet.find('t').expect("le texte contient un t") + 1;
        let (debut, fin) = complet.as_bytes().split_at(position + 1);

        assert!(decodeur.absorber(debut).is_empty());
        let chunks = decodeur.absorber(fin);

        assert_eq!(chunks[0].choices[0].delta.content.as_deref(), Some("été"));
    }

    #[test]
    fn le_marqueur_de_fin_ne_produit_pas_de_chunk() {
        let mut decodeur = DecodeurSse::default();
        assert!(decodeur.absorber(b"data: [DONE]\n\n").is_empty());
    }

    /// Une charge illisible est écartée sans interrompre le flux : l'événement
    /// suivant doit toujours arriver.
    #[test]
    fn un_evenement_illisible_est_ignore_sans_couper_le_flux() {
        let mut decodeur = DecodeurSse::default();
        let paquet = format!("data: {{ceci n'est pas du JSON}}\n\n{}", evenement("a"));

        let chunks = decodeur.absorber(paquet.as_bytes());

        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].choices[0].delta.content.as_deref(), Some("a"));
    }

    #[test]
    fn les_fins_de_ligne_crlf_sont_acceptees() {
        let mut decodeur = DecodeurSse::default();
        let paquet = evenement("a").replace('\n', "\r\n");

        let chunks = decodeur.absorber(paquet.as_bytes());

        assert_eq!(chunks.len(), 1);
    }

    /// Le chunk final d'Albert ne porte aucun choix, seulement l'usage : il doit
    /// se décoder comme les autres.
    #[test]
    fn le_chunk_d_usage_sans_choix_se_decode() {
        let mut decodeur = DecodeurSse::default();
        let paquet = "data: {\"id\":\"c1\",\"object\":\"chat.completion.chunk\",\"created\":1,\
                      \"model\":\"m\",\"choices\":[],\"usage\":{\"prompt_tokens\":7,\
                      \"completion_tokens\":4,\"total_tokens\":11}}\n\n";

        let chunks = decodeur.absorber(paquet.as_bytes());

        assert_eq!(chunks.len(), 1);
        assert!(chunks[0].choices.is_empty());
        assert_eq!(chunks[0].usage.as_ref().unwrap().completion_tokens, 4);
    }
}
