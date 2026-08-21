//! # Pages locales du proxy
//!
//! Expose ce que le proxy sait de lui-même : version, durée de fonctionnement,
//! modèles connus, consommation par modèle et état de la résilience 429. Deux
//! routes, `GET /status` qui renvoie du JSON et `GET /` qui sert une page HTML
//! autonome lisant ce JSON.
//!
//! Une troisième, `GET /chat`, sert un bac à sable : de quoi envoyer un message
//! au proxy depuis le navigateur, sans écrire de JSON ni exposer la clé Albert,
//! pour vérifier une installation en quelques secondes.
//!
//! Une quatrième, `GET /log`, montre les dernières lignes du journal, qu'elle
//! lit sur `GET /journal`. Elle vaut là où le journal du service n'est pas
//! consultable : la tâche planifiée Windows n'écrit sa sortie nulle part, et
//! une machine sans terminal sous la main n'offre pas `journalctl`. Le tampon
//! et sa borne de niveau vivent dans `telemetry::journal_web`.
//!
//! ## Deux protections, pour deux menaces distinctes
//!
//! La première est la **garde sur le bouclage** : la route refuse tout pair
//! dont l'adresse n'est pas locale. Elle vaut même si `PROXY_HOST` est ouvert
//! sur le réseau, puisque la vérification porte sur l'adresse réelle du
//! client et non sur l'interface d'écoute. Elle écarte le réseau local.
//!
//! La seconde est l'**absence de CORS** sur ces routes. Elle ne fait pas
//! double emploi avec la première : une page web ouverte dans le navigateur de
//! l'utilisateur s'adresse elle aussi au bouclage, et la garde la laisserait
//! donc passer. C'est l'absence d'en-tête `Access-Control-Allow-Origin` qui
//! empêche cette page de lire la réponse. Le reste du proxy conserve son CORS
//! permissif, ces routes en sont simplement tenues à l'écart (voir
//! `super::build_router`).
//!
//! Ni l'une ni l'autre ne remplace la seconde, et la page reste en lecture
//! seule : aucune route n'agit sur le proxy, redémarrage compris. `systemctl
//! --user restart llm-proxy` fait déjà ce travail, sans ouvrir de surface.

use super::AppState;
use axum::{
    extract::{ConnectInfo, Query, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::net::SocketAddr;

/// Page d'état, en fichiers séparés embarqués dans le binaire.
///
/// Le style et les scripts vivent à part pour rester lisibles et vérifiables par
/// leurs outils habituels (`node --check index.js` fonctionne directement), mais
/// ils sont réunis au moment de servir : le proxy se déploie en copiant un seul
/// exécutable, il ne doit dépendre d'aucun répertoire de ressources, et la page
/// ne fait ainsi qu'une requête au lieu de quatre.
const SQUELETTE: &str = include_str!("index.html");
const STYLE: &str = include_str!("index.css");
const SCRIPT: &str = include_str!("index.js");

/// Commandes du bandeau (bascule de thème, vérification de version), communes
/// aux trois pages et chargées dans leur en-tête.
const BANDEAU: &str = include_str!("bandeau.js");

/// Pied commun aux trois pages : version, auteurs, dépôt.
///
/// Assemblé à la compilation plutôt que rendu par le script : le bac à sable
/// n'interroge pas `/status` et n'aurait donc pas la version.
const PIED: &str = concat!(
    "<footer class=\"pied\">",
    "<span><a href=\"https://codeberg.org/jbousquie/llm-proxy\" target=\"_blank\" rel=\"noopener\">llm-proxy</a> v",
    env!("CARGO_PKG_VERSION"),
    "</span>",
    "<span>compilé le ",
    env!("BUILD_DATE"),
    " (",
    env!("GIT_SHA"),
    ")</span>",
    "<span>Jérôme Bousquié (ut-capitole), Olivier Booklage (ac-bordeaux)</span>",
    "</footer>"
);

/// Bac à sable, page autonome qui reprend le style de la page d'état.
///
/// Son script tient en quelques dizaines de lignes et reste dans le fichier,
/// contrairement à celui de la page d'état.
const CHAT: &str = include_str!("chat.html");

/// Journal en direct, page autonome elle aussi.
const LOG: &str = include_str!("log.html");

/// Les pages locales, dans l'ordre du bandeau. Une seule source pour les
/// trois : un onglet ajouté ici paraît sur toutes.
const PAGES: [(&str, &str); 3] = [("/", "status"), ("/log", "log"), ("/chat", "bac à sable")];

/// Bandeau de navigation. La page ouverte est marquée et n'est pas un lien
/// vers elle-même.
fn nav(chemin_actif: &str) -> String {
    let onglets: String = PAGES
        .iter()
        .map(|(chemin, libelle)| {
            if *chemin == chemin_actif {
                format!(
                    "<span class=\"onglet actif\" aria-current=\"page\">{}</span>",
                    libelle
                )
            } else {
                format!("<a class=\"onglet\" href=\"{}\">{}</a>", chemin, libelle)
            }
        })
        .collect();
    // Le bouton de vérification ferme la rangée : pas une page, mais une
    // commande du même bandeau.
    format!(
        "<nav class=\"nav\">{}<button class=\"onglet\" id=\"maj\" type=\"button\" \
         title=\"Demander à Codeberg si une version plus récente est publiée\">màj ?</button></nav>",
        onglets
    )
}

/// Assemble la page à partir de ses fichiers.
fn page_assemblee() -> String {
    SQUELETTE
        .replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("/*SCRIPT*/", SCRIPT)
        .replace("<!--NAV-->", &nav("/"))
        .replace("<!--PIED-->", PIED)
}

/// Assemble le bac à sable, qui n'emprunte que le style et la bascule.
fn chat_assemblee() -> String {
    CHAT.replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("<!--NAV-->", &nav("/chat"))
        .replace("<!--PIED-->", PIED)
}

/// Assemble la page du journal, sur le même modèle que le bac à sable.
fn log_assemblee() -> String {
    LOG.replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("<!--NAV-->", &nav("/log"))
        .replace("<!--PIED-->", PIED)
}

/// Renvoie la réponse de refus si le pair n'est pas sur l'interface locale, et
/// `None` s'il peut être servi.
///
/// La comparaison porte sur l'adresse du pair, pas sur celle d'écoute : un
/// proxy exposé par `PROXY_HOST=0.0.0.0` continue donc de réserver ces routes
/// à la machine elle-même.
pub(super) fn refus_hors_bouclage(pair: SocketAddr) -> Option<Response> {
    if pair.ip().is_loopback() {
        return None;
    }

    tracing::warn!(
        "🚫 Page d'état refusée à {} : réservée à l'interface locale",
        pair.ip()
    );
    Some(
        (
            StatusCode::FORBIDDEN,
            "Page d'état réservée à l'interface locale.\n",
        )
            .into_response(),
    )
}

/// Handler de `GET /status` : l'état du proxy en JSON.
pub(super) async fn status_handler(
    State(state): State<AppState>,
    ConnectInfo(pair): ConnectInfo<SocketAddr>,
) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }

    let corps = CorpsStatus {
        proxy: json!({
            "version": env!("CARGO_PKG_VERSION"),
            "commit": env!("GIT_SHA"),
            "compile_le": env!("BUILD_DATE"),
            "nom": state.proxy_nom,
        }),
        backend: json!({
            "url": state.backend.url_backend(),
            "retry_actif": state.backend.retry_actif(),
        }),
        // Réglages en vigueur, tels que la configuration les a fixés au
        // démarrage. Aucune clé ici, ni entière ni tronquée : la route est
        // locale, mais une capture d'écran voyage.
        config: json!({
            "flux": state.stream_enabled,
            "prefixe_modeles": state.anthropic_modeles_prefixe,
            "passthrough": state.passthrough.is_some(),
            "repli_defaut": state.paliers.defaut().modele,
            "raisonnement": state.paliers.defaut().raisonnement.to_string(),
            "timeout_secs": state.backend.timeout_secs(),
        }),
        // Dénominateurs des jauges de quota : la table nommée, puis le plafond
        // relevé sur le compte. Ni l'une ni l'autre, la page garde son repère.
        tpm_limites: json!(state.backend.tpm_limites()),
        tpm_defaut: json!(state.backend.tpm_defaut()),
        throttle: state.backend.instantane_throttle(),
        fenetres_contexte: fenetres_en_json(&state),
        activite: state.backend.metriques().instantane(),
    };

    Json(corps).into_response()
}

/// Corps de `GET /status`.
///
/// L'instantané des métriques est aplati plutôt que recopié champ par champ :
/// une mesure ajoutée à `Instantane` paraît alors dans le JSON sans rien
/// modifier ici. La recopie manuelle avait déjà laissé passer un oubli, les
/// compteurs de traduction n'atteignant pas la page alors qu'ils étaient
/// mesurés.
#[derive(serde::Serialize)]
struct CorpsStatus {
    proxy: serde_json::Value,
    backend: serde_json::Value,
    config: serde_json::Value,
    tpm_limites: serde_json::Value,
    tpm_defaut: serde_json::Value,
    throttle: Vec<crate::backend::retry::InstantaneThrottle>,
    fenetres_contexte: Vec<serde_json::Value>,
    #[serde(flatten)]
    activite: crate::metriques::Instantane,
}

/// Handler de `GET /` : la page HTML.
pub(super) async fn page_handler(ConnectInfo(pair): ConnectInfo<SocketAddr>) -> Response {
    servir_page(pair, page_assemblee())
}

/// Handler de `GET /chat` : le bac à sable.
///
/// Il n'ajoute aucune capacité au proxy, la page se contentant d'appeler
/// `/v1/chat/completions` comme n'importe quel client. Elle évite d'avoir à
/// écrire un JSON à la main pour vérifier une installation.
pub(super) async fn chat_handler(ConnectInfo(pair): ConnectInfo<SocketAddr>) -> Response {
    servir_page(pair, chat_assemblee())
}

/// Handler de `GET /log` : la page du journal.
pub(super) async fn log_handler(ConnectInfo(pair): ConnectInfo<SocketAddr>) -> Response {
    servir_page(pair, log_assemblee())
}

/// Handler de `GET /journal` : les dernières lignes, en JSON.
///
/// `apres` est le rang de la dernière ligne reçue, pour ne redemander que la
/// suite ; sans lui, le tampon entier.
///
/// Ne journalise rien, volontairement : une ligne par relevé se verrait
/// elle-même au relevé suivant.
pub(super) async fn journal_handler(
    ConnectInfo(pair): ConnectInfo<SocketAddr>,
    Query(filtre): Query<FiltreJournal>,
) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }

    let lignes = crate::telemetry::journal_web::journal().depuis(filtre.apres);
    Json(json!({ "lignes": lignes })).into_response()
}

/// Paramètres de `GET /journal`.
#[derive(serde::Deserialize)]
pub(super) struct FiltreJournal {
    apres: Option<u64>,
}

/// Sert une page embarquée, sous la même garde que le reste du module.
fn servir_page(pair: SocketAddr, html: String) -> Response {
    if let Some(refus) = refus_hors_bouclage(pair) {
        return refus;
    }

    // `no-store` : la page est embarquée dans le binaire, donc elle change à
    // chaque redéploiement. Sans cet en-tête, un onglet rouvert peut servir la
    // version précédente depuis le cache du navigateur, avec des chiffres à
    // jour dans un script périmé. Le cas s'est produit pendant la mise au point.
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        html,
    )
        .into_response()
}

/// Met les modèles connus en forme pour le JSON.
///
/// Une entrée par modèle, et non par nom : Albert en déclare deux ou trois pour
/// le même, et la page en montrait autant de lignes.
fn fenetres_en_json(state: &AppState) -> Vec<serde_json::Value> {
    state
        .backend
        .instantane_fenetres()
        .into_iter()
        .map(|m| {
            json!({
                "modele": m.nom,
                "autres_noms": m.autres_noms,
                "fenetre": m.fenetre,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_bouclage_ipv4_et_ipv6_est_accepte() {
        assert!(refus_hors_bouclage("127.0.0.1:52000".parse().unwrap()).is_none());
        assert!(refus_hors_bouclage("127.0.0.53:52000".parse().unwrap()).is_none());
        assert!(refus_hors_bouclage("[::1]:52000".parse().unwrap()).is_none());
    }

    #[test]
    fn une_adresse_de_reseau_local_est_refusee() {
        for adresse in ["192.168.1.20:52000", "10.0.0.5:52000", "172.16.3.1:52000"] {
            let refus = refus_hors_bouclage(adresse.parse().unwrap());
            assert_eq!(
                refus.map(|reponse| reponse.status()),
                Some(StatusCode::FORBIDDEN),
                "adresse {}",
                adresse
            );
        }
    }

    #[test]
    fn une_adresse_publique_est_refusee() {
        assert!(refus_hors_bouclage("203.0.113.7:52000".parse().unwrap()).is_some());
    }

    /// Les pages sont embarquées : elles ne doivent charger aucune ressource
    /// externe, qu'un proxy sur une machine sans accès réseau n'obtiendrait
    /// pas, et qui exposerait au passage la consultation à un tiers.
    ///
    /// Ce sont les chargements automatiques qui sont proscrits, pas les liens :
    /// un `<a href>` vers la documentation ne part qu'au clic, et l'utilisateur
    /// sait alors qu'il quitte sa machine.
    #[test]
    fn la_page_est_autonome() {
        const CHARGEMENTS_EXTERNES: [&str; 6] = [
            "<script src",
            "<link",
            "@import",
            "url(http",
            "src=\"http",
            "fetch(\"http",
        ];

        for page in [page_assemblee(), chat_assemblee(), log_assemblee()] {
            assert!(page.contains("<html"));
            for motif in CHARGEMENTS_EXTERNES {
                assert!(
                    !page.contains(motif),
                    "ressource externe chargée : {}",
                    motif
                );
            }
        }
    }

    /// Le script lit l'état par `etat.<chemin>` : un champ absent du JSON donne
    /// `undefined`, qui se propage en `NaN` ou en `undefined` affiché, sans que
    /// rien n'échoue. Le cas s'est produit deux fois, une mesure oubliée à la
    /// sérialisation puis un champ déplacé de `proxy` vers la racine. La
    /// correspondance se vérifie donc ici plutôt qu'à l'oeil sur la page.
    ///
    /// Le chemin entier est suivi, et non son premier segment : c'est le second
    /// qui manquait la dernière fois.
    #[test]
    fn le_script_ne_lit_que_des_champs_reellement_servis() {
        let servis = serde_json::to_value(corps_de_reference()).expect("corps sérialisable");

        for chemin in chemins_lus_par_le_script() {
            let mut courant = &servis;
            for segment in chemin.split('.') {
                courant = courant.get(segment).unwrap_or_else(|| {
                    panic!("le script lit `etat.{}`, que /status ne sert pas", chemin)
                });
            }
        }
    }

    /// Corps de `/status` de même forme que celui du handler, valeurs vides.
    fn corps_de_reference() -> CorpsStatus {
        CorpsStatus {
            proxy: json!({ "version": "", "commit": "", "compile_le": "", "nom": "" }),
            backend: json!({ "url": "", "retry_actif": false }),
            config: json!({
                "flux": false,
                "prefixe_modeles": false,
                "passthrough": false,
                "repli_defaut": "",
                "raisonnement": "",
                "timeout_secs": 0,
            }),
            tpm_limites: json!({}),
            tpm_defaut: json!(null),
            throttle: Vec::new(),
            fenetres_contexte: Vec::new(),
            activite: crate::metriques::Metriques::new().instantane(),
        }
    }

    /// Méthodes JavaScript appelées sur une valeur lue : elles terminent un
    /// chemin sans en faire partie.
    const METHODES_JS: [&str; 8] = [
        "map", "reduce", "filter", "find", "forEach", "some", "join", "length",
    ];

    /// Relève les chemins `etat.<a>.<b>` du script, sans dépendre d'un moteur
    /// d'expressions régulières que le projet n'embarque pas.
    fn chemins_lus_par_le_script() -> Vec<String> {
        let mut chemins: Vec<String> = Vec::new();

        for morceau in SCRIPT.split("etat.").skip(1) {
            let brut: String = morceau
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
                .collect();

            let segments: Vec<&str> = brut
                .split('.')
                .filter(|s| !s.is_empty())
                .take_while(|s| !METHODES_JS.contains(s))
                .collect();

            if segments.is_empty() {
                continue;
            }
            let chemin = segments.join(".");
            if !chemins.contains(&chemin) {
                chemins.push(chemin);
            }
        }

        assert!(
            chemins.len() > 5,
            "relevé suspect : {} chemin(s) seulement",
            chemins.len()
        );
        chemins
    }

    /// Un marqueur mal orthographié laisserait une page sans style ni script,
    /// visuellement cassée mais servie avec un 200 : l'assemblage se vérifie.
    #[test]
    fn l_assemblage_reunit_les_trois_fichiers() {
        let page = page_assemblee();

        assert!(
            !page.contains("/*STYLE*/"),
            "marqueur de style non remplacé"
        );
        assert!(
            !page.contains("/*SCRIPT*/"),
            "marqueur de script non remplacé"
        );
        assert!(
            !page.contains("/*BANDEAU*/"),
            "marqueur des commandes du bandeau non remplacé"
        );
        // Un fragment propre à chaque fichier, pour constater sa présence.
        assert!(page.contains("--fond:"), "le style n'a pas été inséré");
        assert!(
            page.contains("QUOTA_DEFAUT"),
            "le script n'a pas été inséré"
        );
        assert!(page.len() > SQUELETTE.len());

        // Le bouton de bascule et son écouteur voyagent ensemble : l'un sans
        // l'autre laisse un bouton mort, servi avec un 200 comme le reste.
        for page in [page_assemblee(), chat_assemblee(), log_assemblee()] {
            assert!(
                !page.contains("/*STYLE*/"),
                "marqueur de style non remplacé"
            );
            assert!(
                !page.contains("/*BANDEAU*/"),
                "marqueur des commandes du bandeau non remplacé"
            );
            assert!(page.contains("--fond:"), "le style n'a pas été inséré");
            assert!(
                !page.contains("<!--PIED-->"),
                "marqueur de pied non remplacé"
            );
            assert!(page.contains("Booklage"), "le pied n'a pas été inséré");
            assert!(page.contains("id=\"bascule\""), "bouton de bascule absent");
            assert!(
                page.contains("id=\"maj\""),
                "bouton de vérification de version absent"
            );
            assert!(
                page.contains("colorScheme"),
                "la bascule n'a pas été insérée"
            );
            assert!(
                !page.contains("<!--NAV-->"),
                "marqueur de navigation non remplacé"
            );
        }
    }

    /// Le bandeau des trois pages : chacune porte les trois onglets, et se
    /// marque elle-même. Un onglet manquant enfermerait l'utilisateur sur la
    /// page ouverte, sans rien d'autre qu'un 200 pour le signaler.
    #[test]
    fn chaque_page_porte_les_trois_onglets_et_se_marque() {
        for (chemin, page) in [
            ("/", page_assemblee()),
            ("/chat", chat_assemblee()),
            ("/log", log_assemblee()),
        ] {
            for (_, libelle) in PAGES {
                assert!(
                    page.contains(libelle),
                    "onglet « {} » absent de la page {}",
                    libelle,
                    chemin
                );
            }

            let actif = nav(chemin);
            assert!(
                page.contains(&actif),
                "la page {} ne se marque pas comme ouverte",
                chemin
            );
            assert_eq!(
                page.matches("onglet actif").count(),
                1,
                "la page {} marque plusieurs onglets",
                chemin
            );
        }
    }

    /// Le bac à sable n'appelle que des endpoints réellement montés : une route
    /// renommée d'un côté casserait la page en silence, avec un 404 visible
    /// seulement à l'usage. Les deux côtés sont donc lus à la source, faute de
    /// pouvoir énumérer les routes d'un `Router` axum.
    #[test]
    fn le_bac_a_sable_n_appelle_que_des_routes_montees() {
        const ROUTES_DECLAREES: &str = include_str!("../mod.rs");

        for route in ["/v1/models", "/v1/chat/completions"] {
            let cite = format!("\"{}\"", route);
            assert!(
                CHAT.contains(&cite),
                "le bac à sable n'appelle plus {}",
                route
            );
            assert!(
                ROUTES_DECLAREES.contains(&cite),
                "le bac à sable appelle {}, que le routeur ne monte pas",
                route
            );
        }
    }

    /// Même vérification pour la page du journal et pour les onglets : tout
    /// chemin cité par le bandeau ou par le script doit être monté.
    #[test]
    fn les_pages_locales_ne_citent_que_des_routes_montees() {
        const ROUTES_DECLAREES: &str = include_str!("../mod.rs");

        assert!(
            LOG.contains("\"/journal\""),
            "la page du journal ne lit plus /journal"
        );

        for (chemin, _) in PAGES {
            let cite = format!("\"{}\"", chemin);
            assert!(
                ROUTES_DECLAREES.contains(&cite),
                "le bandeau pointe vers {}, que le routeur ne monte pas",
                chemin
            );
        }
        assert!(
            ROUTES_DECLAREES.contains("\"/journal\""),
            "la page du journal appelle /journal, que le routeur ne monte pas"
        );
    }
}
