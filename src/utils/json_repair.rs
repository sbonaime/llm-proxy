//! # Réparation des arguments JSON d'un tool call
//!
//! Albert renvoie parfois des `tool_calls` natifs dont le champ
//! `function.arguments` n'est pas du JSON valide. Les défauts observés sont
//! toujours les mêmes :
//!
//! - sortie tronquée (chaîne, accolade ou crochet non fermé) quand le modèle
//!   atteint sa limite de jetons au milieu d'un appel d'outil ;
//! - virgule surnuméraire avant une accolade ou un crochet fermant ;
//! - chaîne d'arguments vide ou réduite à des espaces.
//!
//! Le client reçoit alors un `arguments` qu'il ne peut pas parser et abandonne
//! l'appel d'outil. Ce module tente de rétablir un JSON valide.
//!
//! Le balayage suit l'état "dans une chaîne" et les échappements : une accolade
//! écrite dans un littéral (`{"chemin": "a,}"}`) n'est pas prise pour une
//! structure. La pile des ouvrants ferme dans le bon ordre, `{[{` devient `}]}`.
//!
//! La réparation ne devine aucune valeur : elle ferme ce qui est ouvert et
//! retire ce qui est en trop. Un objet tronqué sur une clé sans valeur
//! (`{"a": 1, "b":`) reste irréparable, sinon l'appel d'outil serait plausible
//! et faux.

use serde_json::Value;

/// Nombre maximal de passes de nettoyage des virgules surnuméraires.
///
/// Une seule passe ne suffit pas : la fermeture des structures peut faire
/// apparaître une virgule finale qui n'en était pas une dans l'entrée brute
/// (`{"a":1,` devient `{"a":1,}` une fois l'accolade ajoutée).
const PASSES_VIRGULES: usize = 2;

/// Résultat d'une tentative de réparation.
#[derive(Debug, PartialEq, Eq)]
pub enum Reparation {
    /// La chaîne est déjà du JSON valide : ne rien changer.
    Inutile,
    /// La chaîne a été réparée et parse désormais.
    Reussie(String),
    /// La chaîne reste invalide après réparation.
    Echouee,
}

/// Tente de rendre parsable une chaîne d'arguments de tool call.
///
/// Une entrée vide vaut l'objet vide : c'est la convention des appels d'outil
/// sans paramètre et un `arguments` vide est plus souvent une omission du
/// modèle qu'une vraie erreur.
pub fn reparer(brut: &str) -> Reparation {
    if brut.trim().is_empty() {
        return Reparation::Reussie("{}".to_string());
    }

    if serde_json::from_str::<Value>(brut).is_ok() {
        return Reparation::Inutile;
    }

    let mut candidat = retirer_virgules_surnumeraires(brut.trim());
    candidat = equilibrer_structures(&candidat);
    for _ in 1..PASSES_VIRGULES {
        candidat = retirer_virgules_surnumeraires(&candidat);
    }

    if serde_json::from_str::<Value>(&candidat).is_ok() {
        Reparation::Reussie(candidat)
    } else {
        Reparation::Echouee
    }
}

/// Octets montrés de part et d'autre du défaut.
const CONTEXTE_DEFAUT: usize = 30;

/// Dit pourquoi des arguments ne se lisent pas : l'erreur du parseur et le
/// texte autour du défaut, échappé.
pub fn diagnostiquer(brut: &str) -> String {
    let Err(erreur) = serde_json::from_str::<Value>(brut) else {
        return "JSON valide".to_string();
    };

    // serde_json compte les colonnes en octets, à partir de 1.
    let debut_ligne: usize = brut
        .split('\n')
        .take(erreur.line().saturating_sub(1))
        .map(|ligne| ligne.len() + 1)
        .sum();
    let position = (debut_ligne + erreur.column()).saturating_sub(1);

    let autour: String = brut
        .char_indices()
        .filter(|(octet, _)| {
            octet + CONTEXTE_DEFAUT >= position && *octet < position + CONTEXTE_DEFAUT
        })
        .map(|(_, caractere)| caractere)
        .collect();
    format!("{erreur}, autour de {autour:?}")
}

/// Ferme les chaînes et les structures restées ouvertes à la fin de l'entrée.
///
/// N'enlève jamais de caractère, à une exception près : un antislash orphelin
/// en toute fin d'entrée est retiré, faute de quoi il échapperait le guillemet
/// fermant qu'on ajoute juste après. Une entrée qui comporte déjà plus de
/// fermants que d'ouvrants ressort inchangée.
pub fn equilibrer_structures(entree: &str) -> String {
    let mut pile: Vec<char> = Vec::new();
    let mut dans_chaine = false;
    let mut echappe = false;

    for c in entree.chars() {
        if dans_chaine {
            (dans_chaine, echappe) = avancer_etat_chaine(c, echappe);
            continue;
        }
        // Un fermant dépareillé (plus de fermants que d'ouvrants) tombe dans
        // le bras par défaut : la pile reste intacte et rien n'est supprimé.
        match c {
            '"' => dans_chaine = true,
            '{' | '[' => pile.push(c),
            '}' if pile.last() == Some(&'{') => {
                pile.pop();
            }
            ']' if pile.last() == Some(&'[') => {
                pile.pop();
            }
            _ => {}
        }
    }

    let mut sortie = entree.to_string();
    if dans_chaine {
        if echappe {
            sortie.pop();
        }
        sortie.push('"');
    }
    while let Some(ouvrant) = pile.pop() {
        sortie.push(if ouvrant == '{' { '}' } else { ']' });
    }
    sortie
}

/// Retire les virgules placées juste avant une accolade ou un crochet fermant.
///
/// Les virgules situées à l'intérieur d'un littéral de chaîne sont conservées.
pub fn retirer_virgules_surnumeraires(entree: &str) -> String {
    let caracteres: Vec<char> = entree.chars().collect();
    let mut sortie = String::with_capacity(entree.len());
    let mut dans_chaine = false;
    let mut echappe = false;

    for (position, &c) in caracteres.iter().enumerate() {
        if dans_chaine {
            sortie.push(c);
            (dans_chaine, echappe) = avancer_etat_chaine(c, echappe);
            continue;
        }
        if c == '"' {
            dans_chaine = true;
            sortie.push(c);
            continue;
        }
        if c == ',' && ferme_une_structure(&caracteres[position + 1..]) {
            continue;
        }
        sortie.push(c);
    }
    sortie
}

/// Indique si le premier caractère non blanc de `reste` ferme un objet ou un
/// tableau : la virgule qui le précède est alors surnuméraire.
fn ferme_une_structure(reste: &[char]) -> bool {
    matches!(
        reste.iter().copied().find(|c| !c.is_whitespace()),
        Some('}' | ']')
    )
}

/// Fait avancer d'un caractère l'état d'un littéral de chaîne.
///
/// Renvoie le couple `(toujours dans la chaîne, prochain caractère échappé)`.
fn avancer_etat_chaine(c: char, echappe: bool) -> (bool, bool) {
    if echappe {
        return (true, false);
    }
    match c {
        '\\' => (true, true),
        '"' => (false, false),
        _ => (true, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Raccourci de lecture : la chaîne réparée ou un échec explicite.
    fn repare(brut: &str) -> String {
        match reparer(brut) {
            Reparation::Reussie(json) => json,
            autre => panic!("réparation attendue, obtenu {:?}", autre),
        }
    }

    #[test]
    fn json_valide_reste_inchange() {
        assert_eq!(reparer(r#"{"chemin": "toto.txt"}"#), Reparation::Inutile);
    }

    #[test]
    fn chaine_vide_vaut_objet_vide() {
        assert_eq!(repare(""), "{}");
        assert_eq!(repare("   \n  "), "{}");
    }

    #[test]
    fn virgule_surnumeraire_dans_un_objet() {
        assert_eq!(repare(r#"{"a": 1, "b": 2,}"#), r#"{"a": 1, "b": 2}"#);
    }

    #[test]
    fn virgule_surnumeraire_dans_un_tableau() {
        assert_eq!(repare(r#"{"liste": [1, 2, ]}"#), r#"{"liste": [1, 2 ]}"#);
    }

    #[test]
    fn accolade_non_fermee() {
        assert_eq!(repare(r#"{"a": 1"#), r#"{"a": 1}"#);
    }

    #[test]
    fn chaine_non_fermee() {
        assert_eq!(
            repare(r#"{"chemin": "toto.txt"#),
            r#"{"chemin": "toto.txt"}"#
        );
    }

    /// Une sortie coupée juste après la virgule ne laisse pas d'objet vide
    /// mal formé : la fermeture ajoute l'accolade, la seconde passe retire la
    /// virgule devenue surnuméraire.
    #[test]
    fn virgule_finale_puis_fermeture() {
        assert_eq!(repare(r#"{"a": 1,"#), r#"{"a": 1}"#);
    }

    /// Les fermetures suivent l'ordre d'ouverture : `{[{` se referme en `}]}`.
    #[test]
    fn imbrication_fermee_dans_le_bon_ordre() {
        assert_eq!(
            repare(r#"{"a": [{"b": 1"#),
            r#"{"a": [{"b": 1}]}"#,
            "les fermants doivent suivre l'ordre inverse des ouvrants"
        );
    }

    /// Une accolade écrite dans un littéral n'est pas une structure : la
    /// compter fausserait l'équilibrage.
    #[test]
    fn accolade_dans_un_litteral_ignoree() {
        assert_eq!(
            repare(r#"{"motif": "{{ variable }}""#),
            r#"{"motif": "{{ variable }}"}"#
        );
    }

    /// Une virgule suivie d'une accolade à l'intérieur d'un littéral doit
    /// survivre au nettoyage.
    #[test]
    fn virgule_dans_un_litteral_preservee() {
        let brut = r#"{"code": "let a = {x: 1,}""#;
        assert_eq!(repare(brut), r#"{"code": "let a = {x: 1,}"}"#);
    }

    /// Un guillemet échappé ne ferme pas la chaîne.
    #[test]
    fn guillemet_echappe_ne_ferme_pas_la_chaine() {
        assert_eq!(
            repare(r#"{"texte": "il a dit \"bonjour\""#),
            r#"{"texte": "il a dit \"bonjour\""}"#
        );
    }

    /// Coupure sur un antislash : le laisser échapperait le guillemet ajouté.
    #[test]
    fn antislash_orphelin_retire() {
        assert_eq!(repare(r#"{"texte": "ligne\"#), r#"{"texte": "ligne"}"#);
    }

    /// Le module ne fabrique pas de valeur : une clé sans valeur reste un
    /// échec, plutôt qu'un appel d'outil plausible mais faux.
    #[test]
    fn cle_sans_valeur_reste_irreparable() {
        assert_eq!(reparer(r#"{"a": 1, "b":"#), Reparation::Echouee);
    }

    #[test]
    fn texte_quelconque_reste_irreparable() {
        assert_eq!(reparer("désolé, je ne peux pas"), Reparation::Echouee);
    }

    /// Plus de fermants que d'ouvrants : l'équilibrage n'enlève rien et laisse
    /// le parse échouer.
    #[test]
    fn fermants_excedentaires_non_supprimes() {
        assert_eq!(equilibrer_structures(r#"{"a": 1}}"#), r#"{"a": 1}}"#);
    }

    /// Un saut de ligne réel se lit `\n` dans le diagnostic.
    #[test]
    fn le_diagnostic_montre_un_saut_de_ligne_reel() {
        let brut = "{\"content\": \"import os\nprint(1)\"}";
        assert_eq!(reparer(brut), Reparation::Echouee);

        let diagnostic = diagnostiquer(brut);
        assert!(diagnostic.contains("control character"), "{diagnostic}");
        assert!(diagnostic.contains(r"import os\nprint(1)"), "{diagnostic}");
    }

    #[test]
    fn le_diagnostic_montre_un_echappement_invalide() {
        let brut = r#"{"path": "C:\Users\olivier"}"#;
        assert_eq!(reparer(brut), Reparation::Echouee);

        let diagnostic = diagnostiquer(brut);
        assert!(diagnostic.contains("invalid escape"), "{diagnostic}");
        assert!(diagnostic.contains(r"C:\\Users"), "{diagnostic}");
    }

    /// Le défaut est loin du début, derrière des accents.
    #[test]
    fn le_diagnostic_suit_le_defaut_dans_un_long_texte() {
        let brut = format!(r#"{{"texte": "{}", "chemin": "D:\Été"}}"#, "é".repeat(500));

        let diagnostic = diagnostiquer(&brut);
        assert!(diagnostic.contains(r"D:\\"), "{diagnostic}");
        assert!(diagnostic.len() < 300, "{diagnostic}");
    }

    #[test]
    fn le_diagnostic_d_un_json_valide_le_dit() {
        assert_eq!(diagnostiquer("{}"), "JSON valide");
    }
}
