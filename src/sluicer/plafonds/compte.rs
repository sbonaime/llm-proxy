//! Les plafonds du compte Albert, lus sur `/v1/limits`, qui nomme le modèle de
//! chaque quota.

use super::{
    Plafonds, Pose, QuotaRouteur, QuotasRouteurs, RELEVE_PLAFONDS, RELEVE_PLAFONDS_ECHEC,
    SOURCE_COMPTE, SOURCE_PRUDENT, TIMEOUT_LIMITES,
};
use anyhow::{Context, Result};
use std::time::{Duration, Instant};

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

/// Le plafond à appliquer et d'où il vient.
///
/// Une seule valeur déclarée, elle vaut pour tous. Plusieurs et rien pour dire
/// laquelle va à quel modèle : le plus bas ne fera jamais déborder le vrai. Il
/// bride les modèles mieux dotés, mais un contrôle trop serré coûte de
/// l'attente là où l'absence de contrôle coûte des 429.
pub fn plafond_applicable(declares: &[u64]) -> (Option<u64>, &'static str) {
    if let [unique] = declares {
        return (Some(*unique), SOURCE_COMPTE);
    }
    (declares.iter().copied().min(), SOURCE_PRUDENT)
}

/// Lit les plafonds d'un corps de `/v1/limits`, un jeu par modèle.
pub fn quotas_par_routeur(corps: &str) -> Result<QuotasRouteurs> {
    let compte: LimitesCompte = serde_json::from_str(corps).context("Corps de /limits")?;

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
    /// Lit les quotas du compte et retient le plafond commun. Rend le délai
    /// avant le prochain relevé.
    pub async fn resoudre_tpm(&self) -> Duration {
        let declares = match self.lire_limites_compte().await {
            Ok(valeurs) => valeurs,
            Err(e) => {
                tracing::warn!("⚠  Plafonds TPM du compte illisibles : {:#}", e);
                return RELEVE_PLAFONDS_ECHEC;
            }
        };

        let (retenu, source) = plafond_applicable(&declares);

        let Ok(mut courant) = self.tpm.lock() else {
            return RELEVE_PLAFONDS;
        };
        if courant.map(|pose| pose.valeur) != retenu {
            match retenu {
                Some(valeur) => tracing::info!(
                    "📉 Plafond TPM de repli relevé sur le compte : {} jetons/min",
                    valeur
                ),
                None => tracing::warn!("⚠  Aucun plafond TPM applicable, contrôle suspendu"),
            }
            *courant = retenu.map(|valeur| Pose {
                valeur,
                source,
                depuis: Instant::now(),
            });
        }
        RELEVE_PLAFONDS
    }

    /// Retient les quotas de `/v1/limits` et rend les plafonds TPM distincts.
    async fn lire_limites_compte(&self) -> Result<Vec<u64>> {
        let corps = self.lire_limites().await?;
        let routeurs = quotas_par_routeur(&corps)?;
        let mut declares: Vec<u64> = routeurs.iter().filter_map(|r| r.tpm).collect();
        declares.sort_unstable();
        declares.dedup();

        self.retenir_routeurs(routeurs);
        Ok(declares)
    }

    /// Le corps de `/v1/limits`.
    async fn lire_limites(&self) -> Result<String> {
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

        reponse
            .error_for_status()
            .context("Statut de /limits")?
            .text()
            .await
            .context("Lecture de /limits")
    }
}
