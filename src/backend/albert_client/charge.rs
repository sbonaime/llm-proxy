//! Charge des modèles selon Albert, lue sur `GET /health/models`.
//!
//! Lue seulement pendant que la page d'état tourne : `/status` relance la
//! lecture en tâche de fond quand la dernière a plus de [`FRAICHEUR`]. Aucun
//! appel quand personne ne regarde la page.

use super::AlbertBackend;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Âge au-delà duquel `/status` relance la lecture.
const FRAICHEUR: Duration = Duration::from_secs(30);

/// Albert sonde chacun de ses modèles avant de répondre : 0,9 s mesurée.
const TIMEOUT_SANTE: Duration = Duration::from_secs(10);

/// La dernière lecture, partagée entre les clones du backend.
#[derive(Clone, Default)]
pub(super) struct ChargeAlbert(Arc<Mutex<Releve>>);

#[derive(Default)]
struct Releve {
    /// Couleur par nom de modèle, telle qu'Albert l'écrit.
    couleurs: HashMap<String, String>,
    /// Départ de la dernière lecture : une seule à la fois.
    lancee: Option<Instant>,
    /// Fin de la dernière lecture aboutie.
    lue: Option<Instant>,
}

#[derive(serde::Deserialize)]
struct SanteModeles {
    data: Vec<SanteModele>,
}

#[derive(serde::Deserialize)]
struct SanteModele {
    id: String,
    status: String,
}

impl AlbertBackend {
    /// Couleur de chaque modèle selon Albert, pour la page d'état. Relance la
    /// lecture si elle date. Vide si la dernière lecture a échoué ou si elle
    /// est trop vieille : une couleur périmée tromperait.
    pub fn charge_modeles(&self) -> HashMap<String, String> {
        let Ok(mut releve) = self.charge.0.lock() else {
            return HashMap::new();
        };

        if releve
            .lancee
            .is_none_or(|lancee| lancee.elapsed() >= FRAICHEUR)
        {
            releve.lancee = Some(Instant::now());
            let backend = self.clone();
            tokio::spawn(async move { backend.relever_charge().await });
        }

        // Page rouverte après une pause : la lecture d'alors ne vaut plus.
        if releve.lue.is_some_and(|lue| lue.elapsed() < 2 * FRAICHEUR) {
            releve.couleurs.clone()
        } else {
            HashMap::new()
        }
    }

    async fn relever_charge(&self) {
        let lecture = self.lire_charge().await;
        let Ok(mut releve) = self.charge.0.lock() else {
            return;
        };

        match lecture {
            Ok(couleurs) => {
                releve.couleurs = couleurs;
                releve.lue = Some(Instant::now());
            }
            Err(erreur) => {
                // Relancée toutes les 30 s tant que la page reste ouverte.
                tracing::debug!("Charge des modèles illisible : {:#}", erreur);
                releve.lue = None;
            }
        }
    }

    async fn lire_charge(&self) -> Result<HashMap<String, String>> {
        let corps = self
            .client
            .get(url_sante(&self.config.albert_api_url))
            .header(
                "Authorization",
                format!("Bearer {}", self.config.albert_api_key),
            )
            .timeout(TIMEOUT_SANTE)
            .send()
            .await
            .context("Appel de /health/models")?
            .error_for_status()
            .context("Statut de /health/models")?
            .json::<SanteModeles>()
            .await
            .context("Lecture de /health/models")?;

        Ok(corps
            .data
            .into_iter()
            .map(|modele| (modele.id, modele.status))
            .collect())
    }
}

/// `/health/models` est à la racine d'Albert, hors de `/v1`.
fn url_sante(base: &str) -> String {
    let base = base.trim_end_matches('/');
    let racine = base.strip_suffix("/v1").unwrap_or(base);
    crate::utils::joindre_url(racine, "health/models")
}

#[cfg(test)]
mod tests {
    use super::url_sante;

    #[test]
    fn la_route_de_sante_quitte_v1() {
        for base in [
            "https://albert.api.etalab.gouv.fr/v1",
            "https://albert.api.etalab.gouv.fr/v1/",
        ] {
            assert_eq!(
                url_sante(base),
                "https://albert.api.etalab.gouv.fr/health/models"
            );
        }
        assert_eq!(
            url_sante("http://hote:8000"),
            "http://hote:8000/health/models"
        );
    }
}
