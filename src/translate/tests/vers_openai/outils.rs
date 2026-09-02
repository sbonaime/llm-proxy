//! Traduction des outils déclarés et du choix d'outil.

use super::super::super::*;
use super::super::requete_anthropic;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;

#[test]
fn outils_et_choix_outil_sont_traduits() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "tool", "name": "meteo"},
            "tools": [{
                "name": "meteo",
                "description": "Donne la météo",
                "input_schema": {"type": "object", "properties": {"ville": {"type": "string"}}}
            }],
            "messages": [{"role": "user", "content": "Météo ?"}]
        }"#,
    );

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    let outils = openai.tools.as_ref().expect("tools attendu");
    assert_eq!(outils.len(), 1);
    assert_eq!(outils[0].tool_type, "function");
    assert_eq!(outils[0].function.name, "meteo");
    assert_eq!(outils[0].function.description, "Donne la météo");

    match openai.tool_choice {
        Some(oai::ToolChoice::Object { function, .. }) => {
            assert_eq!(function.name, "meteo");
        }
        _ => panic!("Choix d'outil nommé attendu"),
    }
}

/// Un outil serveur Anthropic n'a pas de schéma et n'a pas d'équivalent Albert :
/// il est écarté au lieu de faire échouer toute la requête. C'est le cas de la
/// recherche web de Claude Code, seul outil de sa requête, d'où le `tool_choice`
/// retiré avec lui : le backend refuse un choix d'outil sans outil déclaré.
#[test]
fn un_outil_serveur_est_ecarte_avec_son_choix_d_outil() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "auto"},
            "tools": [{
                "type": "web_search_20250305",
                "name": "web_search",
                "max_uses": 5
            }],
            "messages": [{"role": "user", "content": "Cherche des informations"}]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    assert!(traduite.requete.tools.is_none());
    assert!(traduite.requete.tool_choice.is_none());
    assert!(traduite.pertes.contains(&"outil_serveur_ignore"));
}

/// Mélange des deux : seul l'outil client survit et le `tool_choice` reste,
/// puisqu'il lui reste un outil à désigner.
#[test]
fn un_outil_client_survit_au_tri_des_outils_serveur() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "tool", "name": "meteo"},
            "tools": [
                {"type": "web_search_20250305", "name": "web_search"},
                {
                    "name": "meteo",
                    "description": "Donne la météo",
                    "input_schema": {"type": "object"}
                }
            ],
            "messages": [{"role": "user", "content": "Météo ?"}]
        }"#,
    );

    let traduite = anthropic_to_openai(req, Raisonnement::Defaut).unwrap();

    let outils = traduite.requete.tools.as_ref().expect("tools attendu");
    assert_eq!(outils.len(), 1);
    assert_eq!(outils[0].function.name, "meteo");
    assert!(traduite.requete.tool_choice.is_some());
    assert!(traduite.pertes.contains(&"outil_serveur_ignore"));
}

/// Un `tool_choice` d'un type inconnu ne doit pas faire échouer la
/// désérialisation de la requête entière : il retombe sur le comportement par
/// défaut d'Anthropic, le libre choix du modèle.
#[test]
fn un_choix_d_outil_inconnu_retombe_sur_auto() {
    let req = requete_anthropic(
        r#"{
            "model": "albert-large",
            "max_tokens": 50,
            "tool_choice": {"type": "type_inedit"},
            "tools": [{"name": "meteo", "input_schema": {"type": "object"}}],
            "messages": [{"role": "user", "content": "Météo ?"}]
        }"#,
    );

    let openai = anthropic_to_openai(req, Raisonnement::Defaut)
        .unwrap()
        .requete;

    match openai.tool_choice {
        Some(oai::ToolChoice::String(mode)) => assert_eq!(mode, "auto"),
        _ => panic!("Choix d'outil auto attendu"),
    }
}
