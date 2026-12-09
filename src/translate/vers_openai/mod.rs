//! Sens Anthropic -> OpenAI (traduction de la requête entrante).

mod messages;
mod outils;

use super::extraction::{extraire_texte_systeme, message_texte};
use super::noter;
use crate::models::anthropic as ant;
use crate::models::openai as oai;
use crate::paliers::Raisonnement;
use anyhow::Result;
use messages::traduire_message;
use outils::{traduire_choix_outil, traduire_outils};
use serde_json::{json, Map};

/// Résultat d'une traduction de requête : la requête OpenAI, ce que la
/// traduction a laissé de côté et l'expansion du nombre de messages.
pub struct RequeteTraduite {
    pub requete: oai::ChatCompletionRequest,
    pub pertes: Vec<&'static str>,
    /// Messages reçus du client, avant traduction.
    pub messages_entrants: u64,
    /// Messages transmis à Albert. Le pontage d'un tour `tool` vers `user` et
    /// l'éclatement des `tool_result` en font un nombre supérieur : l'écart
    /// mesure ce que la traduction ajoute au contexte de chaque requête.
    pub messages_sortants: u64,
}

/// Convertit une requête `/v1/messages` en requête `/v1/chat/completions`.
///
/// `raisonnement` est la politique du palier vers lequel la requête a été
/// routée. Elle décide, avec le champ `thinking` de la requête, de ce que le
/// proxy demande à Albert.
pub fn anthropic_to_openai(
    req: ant::MessagesRequest,
    raisonnement: Raisonnement,
) -> Result<RequeteTraduite> {
    let mut pertes: Vec<&'static str> = Vec::new();
    let messages_entrants = req.messages.len() as u64;

    // Les stop_sequences ne sont pas transmises : la requête OpenAI du proxy ne
    // porte pas de champ `stop` et Claude Code n'en dépend pas.
    if req.stop_sequences.is_some() {
        noter(&mut pertes, "stop_sequences_ignorees");
    }

    let messages = traduire_conversation(req.system, req.messages, &mut pertes);

    let mut extra = Map::new();
    if let Some(actif) = encoder_raisonnement(raisonnement, req.thinking.as_ref()) {
        // Le nom de la clé dépend du gabarit : thinking pour DeepSeek,
        // enable_thinking pour gemma. Chacun ignore l'autre (mesuré le 2026-12-09).
        extra.insert(
            "chat_template_kwargs".to_string(),
            json!({ "thinking": actif, "enable_thinking": actif }),
        );
    }

    // Les outils sont traduits avant la construction de la requête : le filtrage
    // des outils serveur alimente les pertes et son résultat décide du sort du
    // tool_choice.
    let outils = req
        .tools
        .and_then(|outils| traduire_outils(outils, &mut pertes));

    // Un tool_choice sans aucun outil déclaré est un 400 côté backend et c'est
    // exactement ce que devient une requête dont le seul outil était web_search.
    let choix_outil = match &outils {
        Some(_) => req.tool_choice.map(traduire_choix_outil),
        None => None,
    };

    let requete = oai::ChatCompletionRequest {
        model: req.model,
        messages,
        tools: outils,
        tool_choice: choix_outil,
        temperature: req.temperature,
        max_tokens: Some(req.max_tokens),
        // Le backend force de toute façon stream=false ; le handler gère le SSE.
        stream: None,
        extra,
    };

    Ok(RequeteTraduite {
        messages_entrants,
        messages_sortants: requete.messages.len() as u64,
        requete,
        pertes,
    })
}

/// Traduit le prompt système puis la suite des messages. Le système Anthropic
/// devient le premier message OpenAI, de rôle `system`.
fn traduire_conversation(
    system: Option<ant::System>,
    messages: Vec<ant::Message>,
    pertes: &mut Vec<&'static str>,
) -> Vec<oai::Message> {
    let mut traduits: Vec<oai::Message> = Vec::new();

    if let Some(system) = system {
        let texte_systeme = extraire_texte_systeme(&system);
        if !texte_systeme.is_empty() {
            traduits.push(message_texte("system", texte_systeme));
        }
    }

    for message in messages {
        traduire_message(message, &mut traduits, pertes);
    }
    traduits
}

/// Décide s'il faut demander le raisonnement à Albert et sous quelle forme.
///
/// `None` signifie "ne rien envoyer" : la requête part alors sans
/// `chat_template_kwargs`, ce qui est le seul comportement sûr pour les modèles
/// à tokenizer Mistral, qui refusent ce champ par un 400.
///
/// La politique du palier prime sur la demande du client, sauf en mode
/// [`Raisonnement::Client`] où c'est le champ `thinking` de la requête qui
/// tranche. Le budget de jetons qui accompagne `enabled` est sans emploi ici :
/// Albert n'offre pas de réglage d'intensité, seulement un interrupteur.
fn encoder_raisonnement(politique: Raisonnement, demande: Option<&ant::Thinking>) -> Option<bool> {
    match politique {
        Raisonnement::Defaut => None,
        Raisonnement::Actif => Some(true),
        Raisonnement::Coupe => Some(false),
        Raisonnement::Client => match demande {
            Some(ant::Thinking::Enabled {}) => Some(true),
            Some(ant::Thinking::Disabled) => Some(false),
            // Client muet ou valeur non reconnue : rien à demander.
            Some(ant::Thinking::Unknown) | None => None,
        },
    }
}
