//! # Assemblage des pages locales
//!
//! Style, scripts et pied vivent dans des fichiers séparés pour rester
//! lisibles et vérifiables par leurs outils habituels (`node --check` marche
//! sur chacun), mais ils sont réunis au moment de servir : le proxy se déploie
//! en copiant un seul exécutable, il ne doit dépendre d'aucun répertoire de
//! ressources et la page ne fait ainsi qu'une requête au lieu de quatre.

pub(super) const SQUELETTE: &str = include_str!("index.html");
/// Feuille commune aux trois pages, les barres d'allure puis le bandeau à la
/// suite.
pub(super) const STYLE: &str = concat!(
    include_str!("css/index.css"),
    include_str!("css/jauges.css"),
    include_str!("css/bandeau.css")
);

/// Script de la page d'état, un fichier par carte, réunis dans cet ordre.
///
/// L'ordre ne compte que pour la lecture : tout est déclaré avant que le
/// premier relevé ne parte, à la dernière ligne de `page.js`.
pub(super) const SCRIPT: &str = concat!(
    include_str!("js/format.js"),
    include_str!("js/courbe.js"),
    include_str!("js/quota.js"),
    include_str!("js/modeles.js"),
    include_str!("js/criteres.js"),
    include_str!("js/cartes.js"),
    include_str!("js/regulateur.js"),
    include_str!("js/compte-plafonds.js"),
    include_str!("js/compte-allure.js"),
    include_str!("js/compte.js"),
    include_str!("js/reglages.js"),
    include_str!("js/fenetres.js"),
    include_str!("js/bilan.js"),
    include_str!("js/empreinte.js"),
    include_str!("js/page.js"),
);

/// Commandes du bandeau (bascule de thème, vérification de version), communes
/// aux trois pages et chargées dans leur en-tête.
pub(super) const BANDEAU: &str = include_str!("bandeau.js");

/// Pied commun aux trois pages : version, auteurs, dépôt.
///
/// Assemblé à la compilation plutôt que rendu par le script : le bac à sable
/// n'interroge pas `/status` et n'aurait donc pas la version.
pub(super) const PIED: &str = concat!(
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
pub(super) const CHAT: &str = include_str!("chat.html");

/// Journal en direct, page autonome elle aussi.
pub(super) const LOG: &str = include_str!("log.html");

/// Favicon des trois pages, en `data:` plutôt qu'en route servie.
///
/// Sans elle, le navigateur demande `/favicon.ico` de lui-même et le proxy
/// répond 404, ce qui salit la console de l'utilisateur. Un `<link rel="icon">`
/// suffit à l'en dissuader. Le SVG est inline pour ne rien ajouter aux six
/// endpoints, l'exécutable se déployant seul et sans dossier de ressources.
///
/// Le dessin : le préfixe de span du journal, ses deux points bleus et la
/// pastille verte du pouls. Trois formes, un onglet n'en montrant que seize
/// pixels. Elle est reprise **à l'identique** de la page de présentation
/// (branche `pages`) : c'est la même application, elle porte un seul signe.
pub(super) const ICONE: &str = "<link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='5' fill='%2310131a'/%3E%3Ccircle cx='11' cy='11' r='3' fill='%236ea8fe'/%3E%3Ccircle cx='11' cy='21' r='3' fill='%236ea8fe'/%3E%3Ccircle cx='22' cy='16' r='3' fill='%235ec27a'/%3E%3C/svg%3E\">";

/// Les pages locales, dans l'ordre du bandeau. Une seule source pour les
/// trois : un onglet ajouté ici paraît sur toutes.
pub(super) const PAGES: [(&str, &str); 3] =
    [("/", "état"), ("/log", "journal"), ("/chat", "bac à sable")];

/// Bandeau de navigation. La page ouverte est marquée et n'est pas un lien
/// vers elle-même.
pub(super) fn nav(chemin_actif: &str) -> String {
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
pub(super) fn page_assemblee() -> String {
    SQUELETTE
        .replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("/*SCRIPT*/", SCRIPT)
        .replace("<!--NAV-->", &nav("/"))
        .replace("<!--PIED-->", PIED)
        .replace("<!--ICONE-->", ICONE)
}

/// Assemble le bac à sable, qui n'emprunte que le style et la bascule.
pub(super) fn chat_assemblee() -> String {
    CHAT.replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("<!--NAV-->", &nav("/chat"))
        .replace("<!--PIED-->", PIED)
        .replace("<!--ICONE-->", ICONE)
}

/// Assemble la page du journal, sur le même modèle que le bac à sable.
pub(super) fn log_assemblee() -> String {
    LOG.replace("/*STYLE*/", STYLE)
        .replace("/*BANDEAU*/", BANDEAU)
        .replace("<!--NAV-->", &nav("/log"))
        .replace("<!--PIED-->", PIED)
        .replace("<!--ICONE-->", ICONE)
}
