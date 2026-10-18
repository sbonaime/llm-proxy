//! Charge des modèles selon Albert, lue sur `GET /health/models`.
//!
//! Lue seulement carte modèles ouverte, à la demande de la page : tout de
//! suite au chargement ou à l'ouverture de la carte, puis au plus une fois par
//! [`INTERVALLE`] s'il y a eu des requêtes depuis la dernière lecture.

use super::AlbertBackend;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Écart minimal entre deux lectures, hors rechargement de la page.
const INTERVALLE: Duration = Duration::from_secs(60);

/// Albert sonde chacun de ses modèles avant de répondre : 0,9 s mesurée.
const TIMEOUT_SANTE: Duration = Duration::from_secs(10);

/// Ce que la page demande par `?charge` sur `/status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemandeCharge {
    /// Carte modèles repliée, ou appel hors de la page : aucune lecture.
    Aucune,
    /// Carte ouverte : relue après [`INTERVALLE`] s'il y a eu des requêtes.
    Suivre,
    /// Page chargée ou carte qui s'ouvre : relue tout de suite.
    Relire,
}

impl DemandeCharge {
    /// `?charge=relire`, `?charge` ou rien.
    pub fn depuis_parametre(valeur: Option<&str>) -> Self {
        match valeur {
            None => Self::Aucune,
            Some("relire") => Self::Relire,
            Some(_) => Self::Suivre,
        }
    }
}

/// Les couleurs de la dernière lecture aboutie et leur âge.
#[derive(Default)]
pub struct VueCharge {
    pub couleurs: HashMap<String, String>,
    pub depuis: Option<Duration>,
}

/// La dernière lecture, partagée entre les clones du backend.
#[derive(Clone, Default)]
pub(super) struct ChargeAlbert(Arc<Mutex<Releve>>);

#[derive(Default)]
struct Releve {
    /// Couleur par nom de modèle, telle qu'Albert l'écrit.
    couleurs: HashMap<String, String>,
    /// Une lecture est partie et n'est pas revenue.
    en_cours: bool,
    /// Départ de la dernière lecture.
    lancee: Option<Instant>,
    /// Requêtes envoyées à Albert au départ de la dernière lecture.
    requetes: u64,
    /// Fin de la dernière lecture aboutie.
    lue: Option<Instant>,
}

impl Releve {
    /// Les règles dans l'ordre : carte repliée, lecture en cours, page
    /// rechargée, moins d'une minute, aucune requête depuis.
    fn faut_il_lire(&self, demande: DemandeCharge, requetes: u64, maintenant: Instant) -> bool {
        if demande == DemandeCharge::Aucune || self.en_cours {
            return false;
        }
        // Jamais lue depuis le démarrage du proxy : comme une page rechargée.
        let Some(lancee) = self.lancee else {
            return true;
        };
        demande == DemandeCharge::Relire
            || (maintenant.duration_since(lancee) >= INTERVALLE && requetes != self.requetes)
    }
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
    /// Couleur de chaque modèle selon Albert et son âge, pour la page d'état.
    /// Relance la lecture si la demande de la page le justifie. Vide si la
    /// dernière lecture a échoué.
    pub fn charge_modeles(&self, demande: DemandeCharge) -> VueCharge {
        let requetes = self.metriques.requetes_traitees();
        let Ok(mut releve) = self.charge.0.lock() else {
            return VueCharge::default();
        };

        let maintenant = Instant::now();
        if releve.faut_il_lire(demande, requetes, maintenant) {
            releve.en_cours = true;
            releve.lancee = Some(maintenant);
            releve.requetes = requetes;
            let backend = self.clone();
            tokio::spawn(async move { backend.relever_charge().await });
        }

        VueCharge {
            couleurs: releve.couleurs.clone(),
            depuis: releve.lue.map(|lue| lue.elapsed()),
        }
    }

    async fn relever_charge(&self) {
        let lecture = self.lire_charge().await;
        let Ok(mut releve) = self.charge.0.lock() else {
            return;
        };

        releve.en_cours = false;
        match lecture {
            Ok(couleurs) => {
                releve.couleurs = couleurs;
                releve.lue = Some(Instant::now());
            }
            Err(erreur) => {
                // Une couleur ancienne tromperait : le point disparaît.
                tracing::debug!("Charge des modèles illisible : {:#}", erreur);
                releve.couleurs.clear();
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
    use super::{url_sante, DemandeCharge, Releve, INTERVALLE};
    use std::time::{Duration, Instant};

    /// Un relevé lancé à `depart`, quand le proxy avait servi 5 requêtes.
    fn releve_lance(depart: Instant) -> Releve {
        Releve {
            lancee: Some(depart),
            requetes: 5,
            ..Releve::default()
        }
    }

    #[test]
    fn la_lecture_suit_les_regles_dans_l_ordre() {
        let depart = Instant::now();
        let apres_une_minute = depart + INTERVALLE;
        let releve = releve_lance(depart);

        // Carte repliée : rien, même après une minute de trafic.
        assert!(!releve.faut_il_lire(DemandeCharge::Aucune, 9, apres_une_minute));
        // Page rechargée : tout de suite.
        assert!(releve.faut_il_lire(DemandeCharge::Relire, 5, depart));
        // Moins d'une minute : rien.
        let presque = depart + Duration::from_secs(59);
        assert!(!releve.faut_il_lire(DemandeCharge::Suivre, 9, presque));
        // Une minute sans requête : rien.
        assert!(!releve.faut_il_lire(DemandeCharge::Suivre, 5, apres_une_minute));
        // Une minute avec des requêtes : relue.
        assert!(releve.faut_il_lire(DemandeCharge::Suivre, 9, apres_une_minute));
    }

    #[test]
    fn une_lecture_en_cours_bloque_meme_un_rechargement() {
        let depart = Instant::now();
        let releve = Releve {
            en_cours: true,
            ..releve_lance(depart)
        };
        assert!(!releve.faut_il_lire(DemandeCharge::Relire, 9, depart + INTERVALLE));
    }

    #[test]
    fn jamais_lue_vaut_un_rechargement() {
        let releve = Releve::default();
        assert!(releve.faut_il_lire(DemandeCharge::Suivre, 0, Instant::now()));
        assert!(!releve.faut_il_lire(DemandeCharge::Aucune, 0, Instant::now()));
    }

    #[test]
    fn le_parametre_donne_la_demande() {
        assert_eq!(DemandeCharge::depuis_parametre(None), DemandeCharge::Aucune);
        assert_eq!(
            DemandeCharge::depuis_parametre(Some("")),
            DemandeCharge::Suivre
        );
        assert_eq!(
            DemandeCharge::depuis_parametre(Some("relire")),
            DemandeCharge::Relire
        );
    }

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
