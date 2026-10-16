//! Portillon : ce qui peut sortir du texte accumulé et ce qui doit attendre.
//!
//! Albert produit parfois ses appels d'outils dans le texte de la réponse, au
//! lieu du champ `tool_calls` prévu pour cela. Le proxy les rattrape après coup
//! ([`crate::interceptors::tool_call_fixer`]), mais en flux c'est trop tard :
//! ce qui est parti chez le client ne revient pas. Un `<function=` relayé tel
//! quel s'afficherait en clair dans la conversation, là où le client attend un
//! appel d'outil.
//!
//! D'où ce portillon : le texte ne sort que jusqu'au premier endroit qui
//! pourrait ouvrir un tel marqueur, une douzaine d'octets retenus au pire.
//! Rien n'est perdu, seulement retardé : ce qui est retenu part à la fin du
//! flux si le doute était infondé.

/// Ouvertures possibles d'un appel d'outil mal formé.
///
/// Ce sont les marqueurs que reconnaissent [`crate::utils::xml_tool_call`],
/// [`crate::utils::bracket_tool_call`] et [`crate::utils::dsml_tool_call`] :
/// cette liste doit leur rester alignée, sinon un format rattrapé par
/// l'intercepteur passerait le portillon en clair. Un bloc DSML peut s'ouvrir
/// sur une balise fermante, d'où ses deux marqueurs.
const MARQUEURS: [&str; 5] = [
    "<tool_call>",
    "<function=",
    "[TOOL_CALLS]",
    "<｜DSML｜",
    "</｜DSML｜",
];

/// Longueur du plus long suffixe pouvant amorcer un marqueur sans le compléter.
const RETENUE_MAX: usize = 11;

/// Ce que le portillon laisse passer et ce qu'il advient de lui ensuite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Le texte jusqu'à cette position peut sortir ; le portillon reste ouvert.
    Emettre(usize),
    /// Le texte jusqu'à cette position peut sortir, mais un appel d'outil
    /// commence là : le portillon se ferme et c'est l'intercepteur qui dira,
    /// sur le texte complet, ce qu'il advient de la suite.
    Fermer(usize),
}

/// Jusqu'où le texte accumulé peut être émis.
///
/// `depuis` est la position déjà émise : la recherche part de là, ce qui rend le
/// coût proportionnel au delta reçu et non à la longueur totale de la réponse.
/// Aucun marqueur ne peut commencer avant cette position, puisque le portillon
/// aurait justement retenu son amorce.
///
/// La position rendue ne dépend que du texte, jamais du découpage en paquets :
/// un même flux reçu en un bloc ou en cent morceaux produit la même sortie.
pub(crate) fn longueur_emissible(texte: &str, depuis: usize) -> Verdict {
    let Some(reste) = texte.get(depuis..) else {
        return Verdict::Emettre(depuis.min(texte.len()));
    };

    if let Some(position) = MARQUEURS
        .iter()
        .filter_map(|marqueur| reste.find(marqueur))
        .min()
    {
        return Verdict::Fermer(depuis + position);
    }

    // Un marqueur seulement amorcé se trouve forcément à la toute fin : plus
    // loin en arrière, il serait soit complet (cas ci-dessus), soit démenti par
    // les caractères qui l'ont suivi.
    let debut = depuis.max(texte.len().saturating_sub(RETENUE_MAX));
    for position in debut..texte.len() {
        if !texte.is_char_boundary(position) {
            continue;
        }
        let suffixe = &texte[position..];
        if MARQUEURS
            .iter()
            .any(|marqueur| marqueur.starts_with(suffixe))
        {
            return Verdict::Emettre(position);
        }
    }

    Verdict::Emettre(texte.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_texte_ordinaire_sort_en_entier() {
        assert_eq!(
            longueur_emissible("Bonjour les amis", 0),
            Verdict::Emettre(16)
        );
    }

    #[test]
    fn une_amorce_de_marqueur_est_retenue() {
        // "<func" pourrait devenir "<function=", on s'arrête avant.
        assert_eq!(
            longueur_emissible("Je lis le fichier <func", 0),
            Verdict::Emettre(18)
        );
    }

    /// Le chevron seul suffit à faire retenir : c'est le premier caractère de
    /// quatre des cinq marqueurs.
    #[test]
    fn un_chevron_final_est_retenu() {
        assert_eq!(longueur_emissible("texte <", 0), Verdict::Emettre(6));
    }

    /// Le doute levé, le texte retenu repart aussitôt : une balise HTML citée
    /// dans une réponse ne doit pas bloquer le flux.
    #[test]
    fn une_amorce_dementie_repart_aussitot() {
        assert_eq!(longueur_emissible("texte <div>", 0), Verdict::Emettre(11));
    }

    #[test]
    fn un_marqueur_complet_ferme_le_portillon() {
        // La prose qui précède l'appel sort tout de même : ce qui suit, non.
        assert_eq!(
            longueur_emissible("Je vais lire <tool_call>", 0),
            Verdict::Fermer(13)
        );
        assert_eq!(longueur_emissible("<function=lire", 0), Verdict::Fermer(0));
        assert_eq!(
            longueur_emissible("[TOOL_CALLS]lire", 0),
            Verdict::Fermer(0)
        );
    }

    /// Ticket 95 : l'appel DSML peut s'ouvrir sur une balise fermante.
    #[test]
    fn un_appel_dsml_ferme_le_portillon() {
        assert_eq!(
            longueur_emissible("Je lis.\n</｜DSML｜tool_calls>", 0),
            Verdict::Fermer(8)
        );
        assert_eq!(
            longueur_emissible("<｜DSML｜invoke name=\"bash\">", 0),
            Verdict::Fermer(0)
        );
    }

    #[test]
    fn une_amorce_dsml_est_retenue() {
        assert_eq!(longueur_emissible("texte </｜DSML", 0), Verdict::Emettre(6));
    }

    /// La recherche part de la position déjà émise, mais un marqueur qui
    /// apparaît après doit toujours être vu.
    #[test]
    fn la_recherche_depuis_une_position_voit_les_marqueurs_suivants() {
        let texte = "déjà émis, puis <tool_call>";
        let depuis = texte.find(',').expect("le texte contient une virgule");
        assert_eq!(
            longueur_emissible(texte, depuis),
            Verdict::Fermer(texte.find("<tool_call>").expect("marqueur présent"))
        );
    }

    /// Le découpage ne doit jamais tomber au milieu d'un caractère accentué,
    /// sous peine de panique au moment de trancher la chaîne.
    #[test]
    fn le_decoupage_respecte_les_caracteres_multi_octets() {
        let texte = "été été été <";
        let Verdict::Emettre(limite) = longueur_emissible(texte, 0) else {
            panic!("aucun marqueur complet dans ce texte");
        };
        assert!(texte.is_char_boundary(limite));
        assert_eq!(&texte[..limite], "été été été ");
    }

    /// Un texte vide ou déjà entièrement émis ne doit rien produire de plus.
    #[test]
    fn un_texte_entierement_emis_ne_rend_rien_de_plus() {
        assert_eq!(longueur_emissible("abc", 3), Verdict::Emettre(3));
        assert_eq!(longueur_emissible("", 0), Verdict::Emettre(0));
    }

    /// La retenue reste bornée : sur un texte long sans marqueur, tout sort.
    #[test]
    fn la_retenue_reste_bornee() {
        let texte = "a".repeat(10_000);
        assert_eq!(longueur_emissible(&texte, 0), Verdict::Emettre(10_000));
    }
}
