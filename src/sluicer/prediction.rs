//! # Ce qu'une requête va coûter, appris du tour précédent
//!
//! Diviser la taille du corps par quatre suffit sur du texte français (4,10
//! octets par jeton mesurés le 2026-08-29) et se trompe d'un facteur 2,7 sur du
//! base64. En session agentique, il y a bien mieux sous la main : le tour
//! précédent de la même conversation, dont Albert a rendu le compte exact. La
//! requête suivante reprend ce contexte, y ajoute la réponse et le peu que
//! l'agent écrit.
//!
//! Sous-estimer coûte un 429, surestimer coûte quelques secondes d'attente : la
//! prédiction prend une marge.

use crate::models::openai::{Message, MessageContent};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Jetons par octet à défaut de mesure, l'heuristique de
/// `/v1/messages/count_tokens`.
const RATIO_INITIAL: f32 = 0.25;

/// Part de la nouvelle mesure dans la moyenne mobile du ratio. Assez bas pour
/// qu'une requête atypique ne déplace pas la référence.
const LISSAGE: f32 = 0.3;

/// Marge ajoutée à la prédiction. Une sous-estimation coûte un aller-retour et
/// un backoff, une surestimation quelques secondes d'attente.
const MARGE: f32 = 1.05;

/// Au-delà, une conversation est réputée finie et son dernier tour ne prédit
/// plus rien.
const OUBLI: Duration = Duration::from_secs(3600);

/// Octets du premier message retenus dans l'empreinte. De quoi distinguer deux
/// conversations sans dépendre de ce que l'agent y ajoute ensuite.
const DEBUT_CONVERSATION: usize = 256;

/// Ce que le tour précédent d'une conversation a coûté.
struct Dernier {
    octets: usize,
    prompt_tokens: u32,
    completion_tokens: u32,
    vu: Instant,
    /// Tours connus de cette conversation. Un client qui n'enchaîne pas n'a
    /// rien à attendre : le spreader ne retient rien avant le deuxième.
    tours: u32,
}

#[derive(Default)]
struct Tables {
    /// Écart de la dernière prédiction au compte réel, en pourcent. Positif
    /// quand la prédiction majore, ce qu'elle doit faire.
    dernier_ecart_pct: Option<f32>,
    /// Dernier tour connu, par conversation.
    derniers: HashMap<u64, Dernier>,
    /// Jetons par octet observés, par nom canonique de modèle. Les
    /// tokeniseurs diffèrent d'un modèle à l'autre.
    ratios: HashMap<String, f32>,
}

/// Le coût prédit des requêtes, appris de ce qu'Albert a compté.
#[derive(Clone, Default)]
pub(super) struct Prediction {
    tables: Arc<Mutex<Tables>>,
}

impl Prediction {
    /// Jetons d'entrée que cette requête va vraisemblablement coûter.
    ///
    /// Avec un tour précédent connu et un corps qui a grossi, le compte réel de
    /// ce tour sert de base : la conversation reprend le même contexte, plus la
    /// réponse d'Albert, plus ce que l'agent a ajouté. Sinon, faute de mieux,
    /// le ratio jetons/octet du modèle.
    pub(super) fn predire(&self, cle: u64, nom: &str, octets: usize) -> u32 {
        let Ok(tables) = self.tables.lock() else {
            return marge(RATIO_INITIAL * octets as f32);
        };
        let ratio = tables.ratio(nom);

        let brut = match tables.derniers.get(&cle) {
            Some(dernier) if octets >= dernier.octets => {
                dernier.prompt_tokens as f32
                    + dernier.completion_tokens as f32
                    + ratio * (octets - dernier.octets) as f32
            }
            _ => ratio * octets as f32,
        };
        marge(brut)
    }

    /// Retient ce que ce tour a réellement coûté.
    ///
    /// Un `prompt_tokens` nul signale un `usage` absent ou tronqué : il ne dit
    /// rien du coût et n'apprend donc rien.
    pub(super) fn apprendre(
        &self,
        cle: u64,
        nom: &str,
        octets: usize,
        prompt_tokens: u32,
        completion_tokens: u32,
    ) {
        self.apprendre_datee(
            cle,
            nom,
            octets,
            prompt_tokens,
            completion_tokens,
            Instant::now(),
        );
    }

    /// Même chose, à une date donnée : les tests posent des tours anciens sans
    /// attendre, la purge se datant sur l'horloge réelle.
    pub(super) fn apprendre_datee(
        &self,
        cle: u64,
        nom: &str,
        octets: usize,
        prompt_tokens: u32,
        completion_tokens: u32,
        vu: Instant,
    ) {
        if prompt_tokens == 0 || octets == 0 {
            return;
        }
        let Ok(mut tables) = self.tables.lock() else {
            return;
        };

        // Purge à l'insertion : sans elle, la table garde une entrée par
        // conversation vue depuis le démarrage.
        tables
            .derniers
            .retain(|_, dernier| dernier.vu.elapsed() < OUBLI);

        let tours = tables.derniers.get(&cle).map_or(0, |d| d.tours) + 1;
        tables.derniers.insert(
            cle,
            Dernier {
                octets,
                prompt_tokens,
                completion_tokens,
                vu,
                tours,
            },
        );

        let observe = prompt_tokens as f32 / octets as f32;
        let ratio = tables.ratio(nom);
        tables
            .ratios
            .insert(nom.to_string(), (1.0 - LISSAGE) * ratio + LISSAGE * observe);
    }
}

impl Prediction {
    /// Tours connus de cette conversation, et jetons de sortie du dernier.
    ///
    /// Rien tant qu'aucun tour n'a été confirmé : le spreader n'a alors aucune
    /// raison de croire que le client enchaînera.
    pub(super) fn dernier_tour(&self, cle: u64) -> Option<(u32, u32)> {
        let tables = self.tables.lock().ok()?;
        let dernier = tables.derniers.get(&cle)?;
        Some((dernier.tours, dernier.completion_tokens))
    }

    /// Retient l'écart entre ce qui était prédit et ce qu'Albert a compté.
    ///
    /// Ni la prédiction ni le compte ne vivent ici, seul leur rapport intéresse
    /// la page d'état : il dit d'un coup d'oeil si la prédiction suit.
    pub(super) fn noter_ecart(&self, predits: u32, comptes: u32) {
        if comptes == 0 {
            return;
        }
        if let Ok(mut tables) = self.tables.lock() {
            tables.dernier_ecart_pct =
                Some((predits as f32 - comptes as f32) / comptes as f32 * 100.0);
        }
    }

    /// Le dernier écart et le nombre de conversations suivies.
    pub(super) fn instantane(&self) -> (Option<f32>, usize) {
        let Ok(tables) = self.tables.lock() else {
            return (None, 0);
        };
        (tables.dernier_ecart_pct, tables.derniers.len())
    }
}

impl Tables {
    /// Ratio connu du modèle, ou celui par défaut.
    fn ratio(&self, nom: &str) -> f32 {
        self.ratios.get(nom).copied().unwrap_or(RATIO_INITIAL)
    }
}

/// Prédiction majorée de sa marge, arrondie au-dessus.
fn marge(brut: f32) -> u32 {
    (brut * MARGE).ceil() as u32
}

/// Identifie la conversation dont cette requête est un tour.
///
/// Le modèle et le client la bornent, le début du premier message utilisateur
/// la distingue : ce début est ce qui ne bouge plus d'un tour à l'autre, là où
/// la fin du contexte grossit à chaque échange.
pub fn empreinte_conversation(nom: &str, client: &str, messages: &[Message]) -> u64 {
    let mut hacheur = DefaultHasher::new();
    nom.hash(&mut hacheur);
    client.hash(&mut hacheur);

    if let Some(debut) = premier_message_utilisateur(messages) {
        let octets = debut.as_bytes();
        octets[..octets.len().min(DEBUT_CONVERSATION)].hash(&mut hacheur);
    }
    hacheur.finish()
}

/// Texte du premier message de rôle `user`, s'il y en a un.
fn premier_message_utilisateur(messages: &[Message]) -> Option<&str> {
    let message = messages.iter().find(|m| m.role == "user")?;
    match message.content.as_ref()? {
        MessageContent::Text(texte) => Some(texte),
        MessageContent::Parts(parts) => parts.iter().find_map(|part| part.text.as_deref()),
    }
}
