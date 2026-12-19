//! Les plafonds du compte Albert, lus sur `/v1/limits`, qui nomme le modèle de
//! chaque quota.

use super::{
    Plafonds, QuotaRouteur, QuotasRouteurs, RELEVE_PLAFONDS, RELEVE_PLAFONDS_ECHEC, TIMEOUT_LIMITES,
};
use anyhow::{ensure, Context, Result};
use std::time::Duration;

/// Le corps de `/v1/limits`.
#[derive(serde::Deserialize)]
struct LimitesCompte {
    data: Vec<LimitesModele>,
}

/// Une limite du compte. `value` est nul quand la limite n'est pas appliquée.
#[derive(serde::Deserialize)]
struct LimiteCompte {
    #[serde(rename = "type")]
    genre: String,
    value: Option<u64>,
}

/// Les limites d'un modèle, nommé par son identifiant de `/v1/models`.
#[derive(serde::Deserialize)]
struct LimitesModele {
    model: String,
    limits: Vec<LimiteCompte>,
}

/// Lit les plafonds d'un corps de `/v1/limits`, un jeu par modèle.
pub fn quotas_par_routeur(corps: &str) -> Result<QuotasRouteurs> {
    let compte: LimitesCompte = serde_json::from_str(corps).context("Corps de /limits")?;
    ensure!(!compte.data.is_empty(), "Aucun modèle dans /limits");

    let mut routeurs = QuotasRouteurs::new();
    for modele in compte.data {
        let mut quota = QuotaRouteur {
            modele: modele.model,
            ..Default::default()
        };
        for limite in modele.limits {
            match limite.genre.as_str() {
                "rpm" => quota.rpm = limite.value.map(|valeur| valeur as u32),
                "tpm" => quota.tpm = limite.value,
                "rpd" => quota.rpd = limite.value,
                "tpd" => quota.tpd = limite.value,
                _ => {}
            }
        }
        routeurs.push(quota);
    }
    Ok(routeurs)
}

/// Le nom court d'un modèle, retrouvé par ses alias. Un modèle inconnu garde
/// le nom que lui donne Albert.
pub fn nom_court(nom: &str, noms: &[(String, Vec<String>)]) -> String {
    noms.iter()
        .find(|(canonique, autres)| canonique == nom || autres.iter().any(|a| a == nom))
        .map_or(nom, |(canonique, _)| canonique)
        .to_string()
}

impl Plafonds {
    /// Relève les quotas du compte. Rend le délai avant le prochain relevé.
    pub async fn relever(&self) -> Duration {
        match self.lire_limites().await {
            Ok(routeurs) => {
                self.retenir_routeurs(routeurs);
                RELEVE_PLAFONDS
            }
            Err(e) => {
                tracing::warn!("⚠  Plafonds du compte illisibles : {:#}", e);
                RELEVE_PLAFONDS_ECHEC
            }
        }
    }

    /// Les quotas que donne `/v1/limits`.
    async fn lire_limites(&self) -> Result<QuotasRouteurs> {
        let url = crate::utils::joindre_url(&self.compte.url_base, "limits");

        let reponse = self
            .compte
            .client
            .get(&url)
            .header("Authorization", format!("Bearer {}", self.compte.cle))
            .timeout(TIMEOUT_LIMITES)
            .send()
            .await
            .context("Appel de /limits")?;

        // Une clé refusée est le seul échec que la page doit nommer : tout le
        // reste tient à Albert, celui-là tient à la configuration.
        self.noter_refus_cle(reponse.status().as_u16());

        let corps = reponse
            .error_for_status()
            .context("Statut de /limits")?
            .text()
            .await
            .context("Lecture de /limits")?;
        quotas_par_routeur(&corps)
    }
}
